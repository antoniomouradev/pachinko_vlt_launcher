//! Tela de status no X durante o boot (pedido 30/11: VLT ficava preta
//! minutos baixando o jogo e operador achava que estava desligada).
//!
//! Janela própria desenhada direto via X11 (sem programa externo): imagem
//! INTRO do jogo embutida + etapa atual por cima + código da máquina e
//! versão do launcher. Fica SEMPRE no fundo da pilha (`StackMode::BELOW`):
//! quando o jogo abre, a janela dele cobre essa; quando o jogo cai, ela
//! reaparece sozinha com o último status — não precisa fechar/reabrir.
//!
//! Best-effort: sem X (ainda não subiu, Mac de dev) a thread só tenta
//! conectar de novo a cada 2s. Nunca trava o launcher.

use std::sync::{Mutex, OnceLock};
use std::time::Duration;

use log::{info, warn};
use x11rb::connection::{Connection, RequestConnection};
use x11rb::protocol::xproto::*;
use x11rb::protocol::Event;

const SPLASH_PNG: &[u8] = include_bytes!("../assets/splash.png");
const FONT_TTF: &[u8] = include_bytes!("../assets/DejaVuSans-Bold.ttf");

#[derive(Clone, Default, PartialEq)]
struct State {
    title: String,
    lines: Vec<String>,
    footer: String,
    /// Barra de progresso em milésimos (0–1000) abaixo do título; `None` = sem barra.
    progress: Option<u16>,
    /// Relógio no canto (pedido 02/12: mostrar que não travou). Preenchido no loop do X.
    clock: String,
}

static STATE: OnceLock<Mutex<State>> = OnceLock::new();

fn state() -> &'static Mutex<State> {
    STATE.get_or_init(|| {
        std::thread::spawn(run);
        Mutex::new(State::default())
    })
}

/// Etapa atual na tela. Linhas com "Esc" (dica do console) são omitidas —
/// na VLT não tem teclado.
pub fn show(title: &str, lines: &[String]) {
    let mut s = state().lock().unwrap();
    s.title = title.to_string();
    s.lines = lines.iter().filter(|l| !l.contains("Esc")).cloned().collect();
    s.progress = None;
}

/// Barra de progresso (0.0–1.0) na etapa atual; chamar depois de `show`.
/// Guardada em milésimos: redesenha só quando muda de fato.
pub fn set_progress(fraction: f32) {
    state().lock().unwrap().progress = Some((fraction.clamp(0.0, 1.0) * 1000.0) as u16);
}

/// Número da máquina, em destaque acima da etapa (pedido 02/12: sem versões).
pub fn set_footer(footer: String) {
    state().lock().unwrap().footer = footer;
}

fn run() {
    let bg = decode_png(SPLASH_PNG);
    let font = fontdue::Font::from_bytes(FONT_TTF, fontdue::FontSettings::default()).ok();
    let mut logged = false;
    loop {
        if let Err(e) = session(&bg, font.as_ref()) {
            if !logged {
                warn!("Tela de status: X indisponível ({}), tentando de novo", e);
                logged = true;
            }
        }
        std::thread::sleep(Duration::from_secs(2));
    }
}

/// Uma conexão com o X. Volta erro quando o X cai — `run` reconecta.
fn session(bg: &Option<Img>, font: Option<&fontdue::Font>) -> anyhow::Result<()> {
    let (conn, screen_num) = x11rb::connect(Some(":0"))?;
    let screen = conn.setup().roots[screen_num].clone();
    let depth = screen.root_depth;
    let bpp = conn
        .setup()
        .pixmap_formats
        .iter()
        .find(|f| f.depth == depth)
        .map(|f| f.bits_per_pixel)
        .unwrap_or(0);
    if depth != 24 || bpp != 32 {
        // ponytail: só 24/32bpp (todo hardware das VLTs); outro formato = sem tela de status.
        anyhow::bail!("formato de vídeo não suportado (depth {} bpp {})", depth, bpp);
    }
    let lsb = conn.setup().image_byte_order == ImageOrder::LSB_FIRST;

    let geo = conn.get_geometry(screen.root)?.reply()?;
    let (mut w, mut h) = (geo.width, geo.height);
    let win = conn.generate_id()?;
    conn.create_window(
        x11rb::COPY_DEPTH_FROM_PARENT,
        win,
        screen.root,
        0,
        0,
        w,
        h,
        0,
        WindowClass::INPUT_OUTPUT,
        0,
        &CreateWindowAux::new()
            .background_pixel(screen.black_pixel)
            .event_mask(EventMask::EXPOSURE),
    )?;
    conn.configure_window(win, &ConfigureWindowAux::new().stack_mode(StackMode::BELOW))?;
    conn.map_window(win)?;
    let gc = conn.generate_id()?;
    conn.create_gc(gc, win, &CreateGCAux::new())?;
    conn.flush()?;
    info!("Tela de status aberta no X ({}x{})", w, h);

    let max_req = conn.maximum_request_bytes();
    let mut shown: Option<State> = None;
    let mut frame: Vec<u8> = Vec::new();
    loop {
        let mut dirty = false;
        while let Some(ev) = conn.poll_for_event()? {
            if let Event::Expose(e) = ev {
                if e.count == 0 {
                    dirty = true;
                }
            }
        }
        // xrandr do launcher muda o tamanho do root depois (dual = 800x1200).
        let geo = conn.get_geometry(screen.root)?.reply()?;
        if (geo.width, geo.height) != (w, h) {
            w = geo.width;
            h = geo.height;
            conn.configure_window(win, &ConfigureWindowAux::new().width(w as u32).height(h as u32))?;
            shown = None;
        }
        let mut cur = state().lock().unwrap().clone();
        cur.clock = chrono::Local::now().format("%H:%M:%S").to_string();
        if shown.as_ref() != Some(&cur) {
            frame = render(w as usize, h as usize, bg, font, &cur, lsb);
            shown = Some(cur);
            dirty = true;
        }
        if dirty {
            let stride = w as usize * 4;
            let rows = ((max_req.saturating_sub(64)) / stride).max(1);
            for (i, chunk) in frame.chunks(rows * stride).enumerate() {
                conn.put_image(
                    ImageFormat::Z_PIXMAP,
                    win,
                    gc,
                    w,
                    (chunk.len() / stride) as u16,
                    0,
                    (i * rows) as i16,
                    0,
                    depth,
                    chunk,
                )?;
            }
            conn.flush()?;
        }
        std::thread::sleep(Duration::from_millis(250));
    }
}

/// RGB 8 bits.
struct Img {
    w: usize,
    h: usize,
    rgb: Vec<u8>,
}

fn decode_png(bytes: &[u8]) -> Option<Img> {
    let mut dec = png::Decoder::new(std::io::Cursor::new(bytes));
    dec.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = dec.read_info().ok()?;
    let mut buf = vec![0; reader.output_buffer_size()];
    let info = reader.next_frame(&mut buf).ok()?;
    let ch = match info.color_type {
        png::ColorType::Rgb => 3,
        png::ColorType::Rgba => 4,
        png::ColorType::GrayscaleAlpha => 2,
        _ => 1,
    };
    let (w, h) = (info.width as usize, info.height as usize);
    let mut rgb = Vec::with_capacity(w * h * 3);
    for px in buf[..w * h * ch].chunks(ch) {
        if ch >= 3 {
            rgb.extend_from_slice(&px[..3]);
        } else {
            rgb.extend_from_slice(&[px[0]; 3]);
        }
    }
    Some(Img { w, h, rgb })
}

/// Monta o quadro em RGB e converte pro formato do X (BGRX/XRGB).
/// Tela alta (dual empilhada 800x1200, vertical) vira N painéis 4:3 com a
/// INTRO repetida; o texto vai no painel de baixo (tela do jogador).
fn render(w: usize, h: usize, bg: &Option<Img>, font: Option<&fontdue::Font>, st: &State, lsb: bool) -> Vec<u8> {
    let mut rgb = vec![0u8; w * h * 3];
    let panels = ((h as f32 / (w as f32 * 0.75)).round() as usize).max(1);
    let ph = h / panels;
    if let Some(img) = bg {
        for y in 0..h {
            let sy = (y % ph) * img.h / ph;
            for x in 0..w {
                let sx = x * img.w / w;
                let s = (sy.min(img.h - 1) * img.w + sx) * 3;
                rgb[(y * w + x) * 3..(y * w + x) * 3 + 3].copy_from_slice(&img.rgb[s..s + 3]);
            }
        }
    }

    // Faixa escura no terço de baixo do último painel, pro texto ler bem em cima da arte.
    let top = h - ph;
    let band = top + ph * 62 / 100;
    for px in rgb[band * w * 3..].iter_mut() {
        *px = (*px as u16 * 30 / 100) as u8;
    }

    if let Some(font) = font {
        let mut y = band + ph / 40;
        let title_px = ph as f32 * 0.065;
        if !st.footer.is_empty() {
            y += draw_text(&mut rgb, w, h, font, &st.footer, ph as f32 * 0.085, y, [255, 255, 255]);
        }
        if !st.title.is_empty() {
            y += draw_text(&mut rgb, w, h, font, &st.title, title_px, y, [255, 210, 60]);
        }
        if let Some(p) = st.progress {
            y += ph / 40;
            draw_bar(&mut rgb, w, h, y, ph / 28, p as usize);
            y += ph / 28 + ph / 30;
        }
        for line in &st.lines {
            y += draw_text(&mut rgb, w, h, font, line, ph as f32 * 0.05, y, [255, 255, 255]);
        }
    }

    if let (Some(font), false) = (font, st.clock.is_empty()) {
        let px = ph as f32 * 0.03;
        draw_text_right(&mut rgb, w, h, font, &st.clock, px, h - (px * 1.8) as usize, [150, 150, 150]);
    }

    let mut out = Vec::with_capacity(w * h * 4);
    for p in rgb.chunks(3) {
        if lsb {
            out.extend_from_slice(&[p[2], p[1], p[0], 0]);
        } else {
            out.extend_from_slice(&[0, p[0], p[1], p[2]]);
        }
    }
    out
}

/// Barra centralizada (60% da largura) com topo em `y`; `permille` = 0..=1000.
fn draw_bar(rgb: &mut [u8], w: usize, h: usize, y: usize, bh: usize, permille: usize) {
    let (x0, bw) = (w / 5, w * 3 / 5);
    let fill = bw * permille.min(1000) / 1000;
    for yy in y..(y + bh.max(4)).min(h) {
        for xx in x0..x0 + bw {
            let border = yy == y || yy + 1 == (y + bh.max(4)).min(h) || xx == x0 || xx + 1 == x0 + bw;
            let c = if border { [255, 255, 255] } else if xx - x0 < fill { [255, 210, 60] } else { [40, 40, 40] };
            rgb[(yy * w + xx) * 3..(yy * w + xx) * 3 + 3].copy_from_slice(&c);
        }
    }
}

/// Texto pequeno alinhado à direita (relógio do canto).
fn draw_text_right(rgb: &mut [u8], w: usize, h: usize, font: &fontdue::Font, text: &str, px: f32, y: usize, color: [u8; 3]) {
    let tw: f32 = text.chars().map(|c| font.metrics(c, px).advance_width).sum();
    let ascent = font.horizontal_line_metrics(px).map(|m| m.ascent).unwrap_or(px);
    let mut x = (w as f32 - tw - px).max(0.0);
    for c in text.chars() {
        let (m, cov) = font.rasterize(c, px);
        let gx = (x + m.xmin as f32) as isize;
        let gy = (y as f32 + ascent - m.height as f32 - m.ymin as f32) as isize;
        for row in 0..m.height {
            for col in 0..m.width {
                let a = cov[row * m.width + col] as u16;
                let (px_x, px_y) = (gx + col as isize, gy + row as isize);
                if a == 0 || px_x < 0 || px_y < 0 || px_x >= w as isize || px_y >= h as isize {
                    continue;
                }
                let i = (px_y as usize * w + px_x as usize) * 3;
                for k in 0..3 {
                    rgb[i + k] = ((color[k] as u16 * a + rgb[i + k] as u16 * (255 - a)) / 255) as u8;
                }
            }
        }
        x += m.advance_width;
    }
}

/// Texto centralizado com topo em `y`; encolhe se não couber na largura.
/// Retorna a altura usada (pra próxima linha).
fn draw_text(rgb: &mut [u8], w: usize, h: usize, font: &fontdue::Font, text: &str, px: f32, y: usize, color: [u8; 3]) -> usize {
    let width = |px: f32| -> f32 { text.chars().map(|c| font.metrics(c, px).advance_width).sum() };
    let mut px = px;
    let max_w = w as f32 * 0.94;
    if width(px) > max_w {
        px = (px * max_w / width(px)).max(10.0);
    }
    let ascent = font.horizontal_line_metrics(px).map(|m| m.ascent).unwrap_or(px);
    let baseline = y as f32 + ascent;
    let mut x = (w as f32 - width(px)).max(0.0) / 2.0;
    for c in text.chars() {
        let (m, cov) = font.rasterize(c, px);
        let gx = (x + m.xmin as f32) as isize;
        let gy = (baseline - m.height as f32 - m.ymin as f32) as isize;
        for row in 0..m.height {
            for col in 0..m.width {
                let a = cov[row * m.width + col] as u16;
                let (px_x, px_y) = (gx + col as isize, gy + row as isize);
                if a == 0 || px_x < 0 || px_y < 0 || px_x >= w as isize || px_y >= h as isize {
                    continue;
                }
                let i = (px_y as usize * w + px_x as usize) * 3;
                for k in 0..3 {
                    rgb[i + k] = ((color[k] as u16 * a + rgb[i + k] as u16 * (255 - a)) / 255) as u8;
                }
            }
        }
        x += m.advance_width;
    }
    (px * 1.45) as usize
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn render_dual_e_single_sem_panico() {
        let bg = decode_png(SPLASH_PNG);
        assert!(bg.is_some());
        let font = fontdue::Font::from_bytes(FONT_TTF, fontdue::FontSettings::default()).unwrap();
        let st = State {
            title: "Carregando 45%".into(),
            lines: vec!["Sem conexão com a internet".into()],
            footer: "Máquina 8303".into(),
            progress: Some(450),
            clock: "14:52:07".into(),
        };
        for (w, h) in [(800, 600), (800, 1200), (768, 1366), (1, 1)] {
            let f = render(w, h, &bg, Some(&font), &st, true);
            assert_eq!(f.len(), w * h * 4);
            // `SPLASH_DUMP=/dir cargo test splash` grava prévia PPM pra conferir o visual.
            if let Ok(dir) = std::env::var("SPLASH_DUMP") {
                let mut ppm = format!("P6 {} {} 255\n", w, h).into_bytes();
                f.chunks(4).for_each(|p| ppm.extend_from_slice(&[p[2], p[1], p[0]]));
                std::fs::write(format!("{}/splash_{}x{}.ppm", dir, w, h), ppm).unwrap();
            }
        }
    }
}
