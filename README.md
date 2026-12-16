# g7gyro

Giroscópio e acelerômetro reais do **GameSir G7 Pro – Edição Zenless Zone Zero** no Windows, sem o
GameSir Nexus aberto e sem alterar nada no controle.

> **Estado: em construção.** A leitura já funciona com o controle real no dongle, também em segundo plano,
> como serviço. Falta testar dentro de um jogo. Detalhes em [docs/HANDOFF.md](docs/HANDOFF.md).

| Parte | Estado |
|---|---|
| Leitura do IMU (cabo e dongle) | funciona no dongle, em segundo plano como serviço; falta o cabo |
| Calibração e mapeamento gyro → analógico/mouse | lógica pronta; as saídas virtuais vêm na fase 4 |
| Servidor DSU (Ryujinx, Cemu, Dolphin, Eden) | pronto, falta testar nos emuladores |
| Serviço do Windows | funciona; liga e desliga com o controle |
| Controle virtual (Steam Controller e DualSense) | funciona no serviço; falta testar em jogos |
| Janela e ícone perto do relógio | funcionam |
| Vibração | funciona no teste da janela; falta confirmar em jogos |

## Testar no Windows

```powershell
powershell -ExecutionPolicy Bypass -File scripts\test-windows.ps1
```

O script compila, guia os testes com o controle e grava o relatório em `reports\`.
Detalhes em [docs/TESTING.md](docs/TESTING.md).

Para usar direto com um emulador (DSU em `127.0.0.1:26760`):

```powershell
.\target\release\g7gyro-svc.exe --console --dump
```

Para usar em segundo plano, num terminal como administrador:

```powershell
.\target\release\g7gyro-svc.exe --install     # instala ou atualiza, em C:\Program Files\g7gyro
.\target\release\g7gyro-svc.exe --uninstall
```

O Windows inicia a leitura quando o controle conecta, e ela se encerra quando ele volta para a dock. Abra o **g7gyro**
pelo menu Iniciar para escolher o modo, ajustar e testar; o botão direito no ícone perto do relógio tem "Switch mode".

## Desenvolver no Windows

```powershell
git clone -b dev https://github.com/suuukii/g7gyro.git
cd g7gyro
powershell -ExecutionPolicy Bypass -File scripts\setup-windows.ps1   # confere e oferece instalar o que falta
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
```

## Desenvolver no Mac

```bash
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo clippy --target x86_64-pc-windows-msvc --workspace --all-targets -- -D warnings
cargo xwin build --release --target x86_64-pc-windows-msvc --workspace   # gera os .exe

cargo run -p replay -- --synthetic 30 --serve   # servidor DSU com movimento simulado
cargo run -p dsu-probe                          # em outro terminal
```

## Organização

| Crate | Papel |
|---|---|
| `g7-proto` | telemetria, sessão e formato de captura |
| `imu` | calibração e conversão de eixos |
| `mapper` | gyro → analógico/mouse |
| `dsu` | servidor e cliente DSU |
| `config` | arquivo TOML e validação |
| `control` | o que a janela pode pedir ao serviço |
| `engine` | junta os anteriores: um pacote entra, os estados das saídas saem |
| `virtual-pad` | Steam Controller e DualSense virtuais, pelo driver libvirtualgamepad |
| `win-device` | canal GIP do Windows; todo o `unsafe` fica em `ffi` |
| `g7gyro-svc` | o processo de segundo plano (serviço ou console) |
| `g7gyro-ui` | a janela e o ícone perto do relógio (`g7gyro.exe`) |
| `tools/*` | `dsu-probe`, `replay` e `g7gyro-diag` (testes guiados) |

Licença: MIT ou Apache-2.0, à sua escolha. Ver também [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).
Projeto sem vínculo com GameSir, Microsoft, Valve ou HoYoverse.
