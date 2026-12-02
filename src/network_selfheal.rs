//! Self-heal de rede — chamado quando o launcher não consegue falar com o
//! CS. Achado real (24/07): nome de interface muda por motherboard/slot
//! PCI (`eno1` na máquina de referência, `enp1s0`/`enp2s0` numa clonada em
//! hardware diferente) — a config estática do `ifupdown`
//! (`/etc/network/interfaces`, vem hardcoded na imagem golden) nunca ativa
//! DHCP numa interface com nome diferente do gravado. Em vez de depender
//! de reboot pra pegar rede, o launcher confere e conserta sozinho aqui:
//! interface com hardware real mas sem IPv4 configurado → sobe + dhclient.
//! Precisa de `isc-dhcp-client` instalado (pacote `dhclient`).

use std::fs;
use std::process::Command;

pub fn try_self_heal() {
    let Ok(entries) = fs::read_dir("/sys/class/net") else { return };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        if name == "lo" {
            continue;
        }
        if !entry.path().join("device").exists() {
            continue; // sem hardware real por trás (docker0, veth, etc)
        }
        if has_ipv4(&name) {
            continue; // já tem IP, não é essa que tá com problema
        }
        // Sem cabo: dhclient ficava ~60s esperando à toa e travava o retry
        // (achado 02/12 na 0002: 2 placas, cabo só na enp1s0 → 90s pra abrir).
        if fs::read_to_string(entry.path().join("carrier")).map(|c| c.trim() != "1").unwrap_or(true) {
            continue;
        }
        // Já tem dhclient pedindo IP nela (ifup do boot ou -nw anterior).
        // Recente (<30s): deixa negociar. Velho: boot sem cabo deixa o
        // dhclient em backoff de minutos e o cabo plugado depois não pega IP
        // (achado 02/12 na 0002) — mata e pede de novo.
        let pattern = format!("dhclient.* {}$", name);
        let pids: Vec<String> = Command::new("pgrep")
            .args(["-f", &pattern])
            .output()
            .map(|o| String::from_utf8_lossy(&o.stdout).split_whitespace().map(String::from).collect())
            .unwrap_or_default();
        if !pids.is_empty() {
            let youngest = pids
                .iter()
                .filter_map(|pid| Command::new("ps").args(["-o", "etimes=", "-p", pid]).output().ok())
                .filter_map(|o| String::from_utf8_lossy(&o.stdout).trim().parse::<u64>().ok())
                .min()
                .unwrap_or(0);
            if youngest < 30 {
                continue;
            }
            log::warn!("Self-heal de rede: dhclient em {} há {}s sem IP — reiniciando.", name, youngest);
            let _ = Command::new("pkill").args(["-f", &pattern]).status();
        }
        log::warn!("Self-heal de rede: interface {} sem IPv4, tentando subir + dhclient...", name);
        let _ = Command::new("ip").args(["link", "set", &name, "up"]).status();
        // `-nw`: não espera o lease (volta na hora); o ifup do boot também
        // já pode estar pedindo — o próximo retry do launcher vê o resultado.
        match Command::new("dhclient").args(["-nw", &name]).status() {
            Ok(s) if s.success() => log::info!("Self-heal de rede: dhclient em {} rodou OK.", name),
            Ok(s) => log::warn!("Self-heal de rede: dhclient em {} saiu com status {}.", name, s),
            Err(e) => log::warn!("Self-heal de rede: falha ao rodar dhclient em {}: {}", name, e),
        }
    }
}

fn has_ipv4(iface: &str) -> bool {
    Command::new("ip")
        .args(["-4", "-br", "addr", "show", iface])
        .output()
        .ok()
        .map(|o| {
            // Sem IP: "enp1s0    DOWN" (2 campos). Com IP: "enp1s0  UP  192.168.1.5/24" (3+).
            String::from_utf8_lossy(&o.stdout).split_whitespace().count() >= 3
        })
        .unwrap_or(false)
}

