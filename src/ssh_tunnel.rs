//! Túnel SSH reverso até o servidor do ambiente (15/10) — acesso remoto à
//! VLT sem depender de jumpbox no local. Achado real: Diamond com jogo
//! aberto mas sem conectar no RGS, jumpbox do site desligada/emprestada,
//! nenhum jeito de ver a máquina por dentro.
//!
//! Abre `-R 127.0.0.1:<20000+machine_code>:localhost:22` no servidor, com o
//! usuário `tunnel` (sem shell, chave só pode abrir túnel — ver
//! `seguranca/README.md`). Pra entrar: SSH no servidor, depois
//! `ssh -p 28310 game@localhost` (máquina 8310).
//!
//! Chave única embutida no binário (`secrets/`, fora do git). Se vazar, o
//! máximo que dá pra fazer é ocupar uma porta de loopback no servidor.
use log::{info, warn};
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::time::Duration;
use tokio::process::Command;

const KEY: &str = include_str!("../secrets/tunnel_ed25519");
const DIR: &str = "/run/pachinko-tunnel";
const RETRY_SECS: u64 = 30;

/// Porta remota = 20000 + código numérico da máquina (8310 → 28310).
/// Código não numérico (bots, etc.) = sem túnel.
pub fn remote_port(machine_code: &str) -> Option<u16> {
    let n: u16 = machine_code.trim().parse().ok()?;
    (n <= 9999).then_some(20000 + n)
}

fn write_private(path: &Path, content: &str) -> std::io::Result<()> {
    std::fs::write(path, content)?;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))
}

/// Roda pra sempre (spawn no início do launcher). No-op em ambiente sem
/// túnel configurado (`env_config::default_tunnel_host`).
pub async fn run(machine_code: String) {
    let Some((host, host_key)) = crate::env_config::default_tunnel_host() else {
        return;
    };
    let Some(port) = remote_port(&machine_code) else {
        warn!("Túnel SSH: código de máquina '{}' não numérico, túnel desligado.", machine_code);
        return;
    };

    let dir = Path::new(DIR);
    let key_path = dir.join("key");
    let kh_path = dir.join("known_hosts");
    let prepared = std::fs::create_dir_all(dir)
        .and_then(|_| std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700)))
        .and_then(|_| write_private(&key_path, KEY))
        .and_then(|_| write_private(&kh_path, &format!("{} {}\n", host, host_key)));
    if let Err(e) = prepared {
        warn!("Túnel SSH: falha ao preparar {}: {}. Túnel desligado.", DIR, e);
        return;
    }

    let forward = format!("127.0.0.1:{}:localhost:22", port);
    let target = format!("tunnel@{}", host);
    loop {
        info!("Túnel SSH: conectando {} (porta remota {})...", host, port);
        let out = Command::new("ssh")
            .args(["-N", "-T", "-F", "/dev/null", "-i"])
            .arg(&key_path)
            .args(["-o", "IdentitiesOnly=yes", "-o", "BatchMode=yes", "-o", "StrictHostKeyChecking=yes"])
            .arg("-o").arg(format!("UserKnownHostsFile={}", kh_path.display()))
            // Porta ainda presa por sessão velha no servidor (queda de rede) =
            // sai e tenta de novo, em vez de ficar conectado sem túnel.
            .args(["-o", "ExitOnForwardFailure=yes", "-o", "ServerAliveInterval=30", "-o", "ServerAliveCountMax=3", "-o", "ConnectTimeout=15"])
            .args(["-R", &forward, &target])
            .kill_on_drop(true)
            .output()
            .await;
        match out {
            Ok(o) => warn!(
                "Túnel SSH caiu ({}): {}. Tentando de novo em {}s.",
                o.status,
                String::from_utf8_lossy(&o.stderr).trim(),
                RETRY_SECS
            ),
            Err(e) => warn!("Túnel SSH: falha ao rodar ssh: {}. Tentando de novo em {}s.", e, RETRY_SECS),
        }
        tokio::time::sleep(Duration::from_secs(RETRY_SECS)).await;
    }
}

#[cfg(test)]
mod tests {
    use super::remote_port;

    #[test]
    fn porta_remota() {
        assert_eq!(remote_port("8310"), Some(28310));
        assert_eq!(remote_port("0002"), Some(20002));
        assert_eq!(remote_port("bot-pb-01"), None);
        assert_eq!(remote_port("12345"), None);
    }
}
