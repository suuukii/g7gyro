# Testes

## No Windows, com o controle

Pré-requisitos: Windows 11 x64, Rust (toolchain MSVC) e Visual Studio Build Tools com C++. Se faltar o
Rust, o script mostra como instalar. Feche o GameSir Nexus antes.

```powershell
powershell -ExecutionPolicy Bypass -File scripts\test-windows.ps1                 # tudo
powershell -ExecutionPolicy Bypass -File scripts\test-windows.ps1 -Phase 1        # leitura e botões
powershell -ExecutionPolicy Bypass -File scripts\test-windows.ps1 -Phase 2        # eixos e escala
powershell -ExecutionPolicy Bypass -File scripts\test-windows.ps1 -Phase 3        # DSU
powershell -ExecutionPolicy Bypass -File scripts\test-windows.ps1 -SkipHardware   # só compilar e testar
```

Siga as instruções na tela. Ctrl+C interrompe os testes com o controle; o que já foi medido é salvo.

## Relatório

Em `reports\`, dentro do projeto: `latest.md` (cópia do último) e uma pasta por rodada com
`report.md`, `report.json`, `build.log`, `test.log`, `device-N.txt` e `captures\*.bin`. Tudo isso vai para o git, menos os `.log`:

```powershell
git add reports
git commit -m "test: add hardware report"
git push
```

Quando a compilação ou um teste falha, o fim do log aparece no próprio `report.md`.

`report.json`, `schema` 1:

| Campo | Conteúdo |
|---|---|
| `commit`, `phase`, `date`, `passed` | identificação e resultado geral |
| `steps[]` | `id`, `title`, `ok`, `exit_code`, `seconds` |
| `environment` | Windows, GameInput, programas relacionados, GUIDs de interface do controle |
| `hardware.checks[]` | `link`, `id`, `title`, `status` (`pass`/`fail`/`info`/`skipped`), `detail`, `data` |
| `hardware.answers[]` | respostas às perguntas em aberto |
| `service` | taxa, memória, CPU e latência do `g7gyro-svc` |

## Capturas

`.bin` = `G7CAP\0\1\0`, seguido de registros com o tempo em µs (`u64` LE) e os 60 bytes da telemetria.
`cargo run -p replay -- arquivo.bin` mostra as estatísticas em qualquer sistema; com `--serve`, reproduz
o movimento em tempo real pelo DSU.

## Janela de testes

Os testes com o controle abrem a janela "g7gyro - testes", porque o Windows só entrega o controle a um
programa comum enquanto a janela dele está em foco. Responda e tecle Enter **nela**. Fundo vermelho
significa que ela perdeu o foco. Fechar a janela interrompe os testes, e o relatório é gravado mesmo assim.

Enquanto o g7gyro não rodar como serviço, "Serviço em segundo plano" falha por esse mesmo motivo.
