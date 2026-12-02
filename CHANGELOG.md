# Changelog

Formato livre, ordem cronológica (mais recente primeiro). Cobre o launcher
(`pachinko_vlt_launcher`); mudanças no jogo/cliente ficam no changelog do
repositório do jogo.

## 0.2.32 (2026-12-02)

- Jogo só fecha por falta de servidor depois de 6 heartbeats SEGUIDOS
  falhando (~3 min); era 2 (~1 min). No Diamond, com o link lotado (10
  máquinas baixando o jogo), internet ruim mas viva fazia o jogo fechar e
  abrir sem parar. Qualquer heartbeat que passa zera a contagem.
- Download do jogo: timeout de conexão (20s) e de chunk parado (60s sem
  receber nenhum byte → aborta e o loop tenta de novo). Sem limite de tempo
  total (o de 300s da requisição inteira foi tirado na 0.2.28-1 por
  descartar download lento que estava andando). No Diamond 02/12, 3
  máquinas ficaram travadas pra sempre em 13–75 MB. Testado na 0002:
  servidor bloqueado no meio do download → desistiu em ~65s, rebaixou
  quando liberou.

## 0.2.31 (2026-12-02)

- Tela de status no X desde o boot (`splash.rs`) — antes ficava preto até
  o jogo abrir e o operador achava que a máquina estava desligada. Imagem
  INTRO do jogo embutida, "Máquina NNNN" em destaque e relógio no canto
  (mostra que não travou). Mensagens (pedido do chefe, sem versões nem
  texto técnico — detalhe só no log):
  - "Aguardando Conexão"; depois de 1 min sem CS, + "Sem conexão com a
    internet" (pode ter cabo e não ter internet);
  - "Carregando NN%" com barra de progresso no download, "Carregando" ao
    reabrir;
  - "Apenas uma tela conectada" / "Nenhuma tela conectada";
  - "Erro ao iniciar / Tentando de novo...".
  Desenhada direto via X11 (`x11rb`, `fontdue`, `png`, Rust puro), sempre
  no fundo da pilha: o jogo cobre, e se o jogo cair ela reaparece. X agora
  sobe antes de pedir token ao CS.
- Telas: pachinko3 precisa de 2. Contagem pelo DRM
  (`/sys/class/drm/card*-*/status`) antes de baixar/abrir o jogo; com 1 ou
  0 fica no aviso e abre sozinho quando a 2ª tela volta (remonta o layout
  na hora, antes dava "layout não confere" e perdia 30s). Com 0 telas, bip
  baixo a cada 10s (`aplay` no card 0, ~5% efetivo). Com 1 tela o layout
  fica horizontal 800x600 (antes `--rotate left`, legado
  single_screen_vertical) e saídas desconectadas levam `--off` (monitor
  arrancado com X de pé seguia ativo e o aviso saía na metade invisível).
  Monitor que cai com o jogo aberto não fecha o jogo (decisão do usuário).
- Rede: retry do token a cada 5s sem rede (era 30s). Self-heal pula placa
  sem cabo (`carrier`), usa `dhclient -nw` e, se o dhclient do boot está
  há 30s+ sem IP com cabo ligado (boot sem cabo deixa em backoff de
  minutos), mata e pede de novo — reconectar o cabo volta em ~5s.
- Sem conexão com o servidor no meio do jogo: 2 heartbeats falhos
  (~1 min) fecham o jogo e mostram "Aguardando Conexão"; reabre sozinho
  quando a rede volta (rodada em andamento continua pelo resume do RGS).
- Removido o `chvt` pro VT1 depois que o jogo sai (deixava console preto
  por cima do aviso).

## 0.2.30 (2026-11-19)

- Volume padrão no boot do build `pb` (Paraíba/Diamond) caiu de 70% pra
  10% (`env_config::default_volume_percent`). Pedido do salão — 70%
  estourava. Demais ambientes sem mudança (`street` 50%, resto 70%).

## 0.2.29 (2026-10-15)

- Túnel SSH reverso até o servidor (`ssh_tunnel.rs`), só no build `pb` —
  acesso remoto à VLT sem jumpbox (Diamond ficou sem jumpbox, jogo aberto
  sem conectar no RGS e sem como olhar a máquina). Abre
  `127.0.0.1:<20000+machine_code>` no pb-server (8310 → 28310), reconecta
  sozinho a cada 30s. Entrar: SSH no pb-server, depois
  `ssh -p 28310 game@localhost`.
- Usuário `tunnel` no pb-server: sem shell, chave só permite `-R` em
  loopback (`permitlisten="127.0.0.1:*"`), `-L` bloqueado
  (`permitopen` pra porta fechada). Chave privada embutida no binário vem
  de `secrets/` (fora do git, original em `~/.ssh/pachinko_vlt_tunnel_ed25519`
  no Mac do Antonio). Host key do servidor pinada (`env_config.rs`).
- Base: 0.2.28-1 (commit `67328f2`), sem as mudanças do Zylott em
  andamento. Herda o download sem timeout de requisição inteira da
  0.2.28-1 — máquinas do Diamond ainda em 0.2.28 cortavam o download do
  jogo em 300s.

## 0.2.25 (2026-08-25)

- Domínio do stage-gang trocou de `pachinko-teste.espindola.software` pra
  `p3-sp-teste.espindola.software` — atualizado o default embutido
  (`env_config.rs`, variant `street`). DNS do domínio antigo já parou de
  resolver na hora da troca (achado 25/08) — cert LE novo emitido, nginx e
  `game_registry_service` do stage-gang já reapontados também.

## 0.2.24 (2026-08-25)

- `--machineId` passado pro jogo no spawn (`cfg.machine_code`) — faltava,
  achado 25/08. Sem isso o jogo caía no hardcoded `vltMachineId = "5"`
  (`GameControl.hx`). Jogo já lia `--machineId`/`--machine-id`/
  `--machine_id` desde antes (`RuntimeConfig.hx::applyMachineId`), só o
  launcher nunca mandava.

## 0.2.23 (2026-08-25)

- Removida a CA privada interna (`tls.rs`, `certs/pachinko_internal_ca.pem`)
  embutida no binário desde a 0.2.19 — existia só pra permitir TLS de
  verdade contra stage-gang, que na época só tinha IP fixo (sem domínio
  público, cert não emitido pra IP puro). Desde 25/08 stage-gang tem
  domínio real (`pachinko-teste.espindola.software`) com Let's Encrypt
  real, então a CA extra não é mais necessária — todos os clientes HTTP
  voltam a validar só com as CAs públicas do sistema.
- URLs padrão (`CS_URL`/`GAME_REGISTRY_URL`) agora são escolhidas em
  **tempo de compilação** por ambiente, via `LAUNCHER_ENV` (novo módulo
  `env_config.rs`) — bate 1:1 com a variante física da máquina: `cargo
  build --release` (ou `LAUNCHER_ENV=vlt`) sai com default Contabo,
  `LAUNCHER_ENV=street cargo build --release` sai com default
  stage-gang. Motivo: vamos ter mais ambientes com o tempo, e antes só
  existia 1 default hardcoded (Contabo) em 3 lugares (`main.rs`,
  `config/mod.rs`, `service/linux.rs`) — agora é 1 fonte de verdade,
  ambiente novo (fora `vlt`/`street`) = 1 linha em cada função de
  `env_config.rs`.
  Também tirado o hardcode de `CS_URL`/`GAME_REGISTRY_URL` do
  `service/pachinko-launcher.service` estático (usado pelo `build.sh` /
  `install_service.sh`) — sobrescrevia via `Environment=` o default já
  certo embutido no binário, fazendo o `LAUNCHER_ENV` de build não ter
  efeito nesse caminho de instalação.

## 0.2.22 (2026-08-24)

- Removida a migração automática de servidor introduzida na 0.2.21 —
  era temporária, só pra destravar a migração de Morango sem acesso
  remoto às máquinas. Essa versão volta a ser "limpa" (sem redirect
  embutido pra nenhum servidor específico).

## 0.2.21 (2026-08-24) — **build especial, só pra migração Contabo → stage-gang**

- Migração automática de servidor embutida no binário: depois de um
  update de launcher aplicado com sucesso (self-check OK), reescreve
  `launcher_settings.json` (`cs_url`/`game_registry_url` → stage-gang)
  sozinho e reinicia o serviço — usado porque não havia acesso remoto
  (SSH) às máquinas físicas de Morango pra editar isso na mão.
  Hardcoded, unidirecional (só Contabo → stage-gang), removido na 0.2.22.

## 0.2.20 (2026-08-24)

- Fix: comando `update_launcher` do heartbeat não pulava mais só por
  bater o número da versão — `apply_update` já decide por hash
  (`already_ready`), então republicar a mesma versão com conteúdo
  diferente agora é aplicado corretamente. Também corrige o bug de
  `pending_launcher_version` ficar preso pra sempre quando a versão já
  batia (o launcher nunca reportava de volta pra CS nesse caso,
  bloqueando qualquer outro comando — game update, restart, reboot —
  atrás dele).

## 0.2.19 (2026-08-24)

- CA interna própria embutida no binário (`tls.rs`) — permite TLS de
  verdade contra servidores sem domínio público (só IP fixo, ex:
  stage-gang), sem precisar instalar certificado no trust store do SO
  de cada máquina. Validação de cadeia continua real, só reconhece mais
  uma raiz confiável além das públicas do sistema.
- Aplicado em todos os clientes HTTP que falam com CS/registry
  (`api::build_client`, `api::download_bytes_with_progress`,
  `update::download_and_extract`, `update::report_update`) — exceto o
  check de conectividade genérico (`https://1.1.1.1`), que continua só
  com as CAs públicas.

## 0.2.18 (2026-08-24)

- `rgs_url`/`rgs_port` (que a CS já devolvia no `/launcher` mas eram
  campos mortos, nunca lidos) agora são combinados e passados pro jogo
  via `--rgs-url` no spawn — mesmo padrão já usado pro `--token`. O jogo
  (ver `RuntimeConfig.hx::applyRgsUrl`, cliente) passa a saber
  dinamicamente qual RGS usar, sem depender só do `--env=prod|stage|
  local` fixo compilado no binário do jogo. Permite trocar de backend
  sem rebuild do jogo.
