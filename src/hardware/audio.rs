use anyhow::{Context, Result};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use std::f32::consts::PI;
use std::process::Command;
use std::time::Duration;

const TEST_TONE_HZ: f32 = 440.0;

/// Seta o volume — hoje fixo, sem configuração por máquina/backend ainda
/// (ver BACKLOG.md "Controle de volume via launcher"). Achado real: a
/// máquina tem 2 cartões de som (`cat /proc/asound/cards`) — card 0 é o
/// mesmo controlador USB do painel de botões (CSCTEK, "USB Audio and
/// HID") e é ele que fala com a saída P2 física; card 1 (`HDA Intel PCH`)
/// só tem saídas HDMI, sem relação com o áudio real dessa máquina. Tentar
/// mexer no PulseAudio (sink HDMI) ou no ALSA "Master" (card default,
/// também HDMI) não tinha efeito nenhum — o controle certo é `PCM` no
/// card 0 especificamente (`amixer -c 0 sset PCM`). Best-effort: loga e
/// segue se o card/controle não existir nessa máquina, não trava o boot.
pub fn set_volume(percent: u8) {
    match Command::new("amixer")
        .args(["-c", "0", "sset", "PCM", &format!("{}%", percent)])
        .output()
    {
        Ok(o) if o.status.success() => log::info!("Volume setado pra {}%.", percent),
        Ok(o) => log::warn!(
            "amixer saiu com status {} setando volume: {}",
            o.status,
            String::from_utf8_lossy(&o.stderr)
        ),
        Err(e) => log::warn!("Falha ao rodar amixer pra setar volume: {}", e),
    }
}

/// Volume do bip de "sem tela" — fração da amplitude máxima, por cima do
/// PCM do card 0 (10% no build pb). Pedido 02/12: baixo, só quem está do
/// lado da máquina escuta. 0.10 ficou baixo demais no teste da 0002 (com o
/// volume geral em 13% dava ~1%); 0.40 ≈ 5% efetivo, pedido do usuário.
/// ponytail: knob de calibração, ajustar no teste.
const BEEP_AMPLITUDE: f32 = 0.40;

/// Bip curto (880 Hz, 150 ms) no card 0 (saída P2 real, ver `set_volume`)
/// via `aplay` — sem depender do X/PulseAudio, funciona sem tela nenhuma.
/// Best-effort: falha só loga.
pub fn beep() {
    use std::io::Write;
    const RATE: u32 = 44_100;
    let n = RATE as usize * 150 / 1000;
    let mut wav = Vec::with_capacity(44 + n * 2);
    let data_len = (n * 2) as u32;
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&(36 + data_len).to_le_bytes());
    wav.extend_from_slice(b"WAVEfmt ");
    wav.extend_from_slice(&16u32.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes()); // PCM
    wav.extend_from_slice(&1u16.to_le_bytes()); // mono
    wav.extend_from_slice(&RATE.to_le_bytes());
    wav.extend_from_slice(&(RATE * 2).to_le_bytes());
    wav.extend_from_slice(&2u16.to_le_bytes());
    wav.extend_from_slice(&16u16.to_le_bytes());
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&data_len.to_le_bytes());
    for i in 0..n {
        let t = i as f32 / RATE as f32;
        let v = (t * 880.0 * 2.0 * PI).sin() * BEEP_AMPLITUDE * i16::MAX as f32;
        wav.extend_from_slice(&(v as i16).to_le_bytes());
    }
    let child = Command::new("aplay")
        .args(["-q", "-D", "plughw:0,0", "-"])
        .stdin(std::process::Stdio::piped())
        .spawn();
    match child {
        Ok(mut c) => {
            if let Some(mut stdin) = c.stdin.take() {
                let _ = stdin.write_all(&wav);
            }
            let _ = c.wait();
        }
        Err(e) => log::warn!("Bip: falha ao rodar aplay: {}", e),
    }
}

pub fn list_output_devices() -> Result<Vec<String>> {
    let host = cpal::default_host();
    let devices = host
        .output_devices()
        .context("Falha ao listar dispositivos de áudio")?;

    Ok(devices.filter_map(|d| d.name().ok()).collect())
}

/// Toca um tom de 440Hz por `duration` no dispositivo escolhido, direto por
/// nome (o mesmo retornado por `list_output_devices`).
pub fn play_test_tone(device_name: &str, duration: Duration) -> Result<()> {
    let host = cpal::default_host();
    let device = host
        .output_devices()
        .context("Falha ao listar dispositivos de áudio")?
        .find(|d| d.name().map(|n| n == device_name).unwrap_or(false))
        .ok_or_else(|| anyhow::anyhow!("Dispositivo de áudio não encontrado: {}", device_name))?;

    let supported_config = device
        .default_output_config()
        .context("Falha ao obter configuração padrão do dispositivo")?;
    let sample_format = supported_config.sample_format();
    let config: cpal::StreamConfig = supported_config.into();
    let sample_rate = config.sample_rate.0 as f32;
    let channels = config.channels as usize;

    let mut clock = 0f32;
    let mut next_sample = move || {
        clock = (clock + 1.0) % sample_rate;
        (clock * TEST_TONE_HZ * 2.0 * PI / sample_rate).sin() * 0.3
    };

    let err_fn = |err| log::error!("Erro no stream de áudio: {}", err);

    let stream = match sample_format {
        cpal::SampleFormat::F32 => device.build_output_stream(
            &config,
            move |data: &mut [f32], _| {
                for frame in data.chunks_mut(channels) {
                    let value = next_sample();
                    frame.iter_mut().for_each(|s| *s = value);
                }
            },
            err_fn,
            None,
        ),
        cpal::SampleFormat::I16 => device.build_output_stream(
            &config,
            move |data: &mut [i16], _| {
                for frame in data.chunks_mut(channels) {
                    let value = (next_sample() * i16::MAX as f32) as i16;
                    frame.iter_mut().for_each(|s| *s = value);
                }
            },
            err_fn,
            None,
        ),
        cpal::SampleFormat::U16 => device.build_output_stream(
            &config,
            move |data: &mut [u16], _| {
                for frame in data.chunks_mut(channels) {
                    let value = ((next_sample() * i16::MAX as f32) + i16::MAX as f32) as u16;
                    frame.iter_mut().for_each(|s| *s = value);
                }
            },
            err_fn,
            None,
        ),
        other => anyhow::bail!("Formato de amostra não suportado: {:?}", other),
    }
    .context("Falha ao construir stream de saída")?;

    stream.play().context("Falha ao tocar tom de teste")?;
    std::thread::sleep(duration);
    stream.pause().context("Falha ao parar tom de teste")?;
    drop(stream);

    Ok(())
}
