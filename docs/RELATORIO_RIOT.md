# Relatório para o suporte da Riot Games

**Assunto:** esclarecimento sobre um driver de controle virtual instalado neste computador

> Antes de enviar: preencha os campos entre colchetes, confira se tudo ainda é verdade e apague este aviso.
> Anexe a mensagem de erro ou de suspensão. Não afirme nada que você não possa confirmar.

## Pedido

- Riot ID: [preencher]
- Jogo e região: [preencher]
- Data, hora e código da suspensão ou do erro: [preencher]

Peço a revisão manual da restrição. Este computador tem um driver de controle virtual de uso pessoal, descrito
abaixo, que pode ter sido confundido com ferramenta de trapaça. Se esse tipo de driver não for permitido, peço que
me informem; eu o removo.

## O que está instalado

**g7gyro** é um programa pessoal, em desenvolvimento, que lê o giroscópio de um controle GameSir G7 Pro e o
repassa a jogos da Steam, a ports nativos e a emuladores por meio de um controle virtual.

| Item | Valor |
|---|---|
| Driver | libvirtualgamepad 0.1.0-beta.11 (`VibeshineVhfGamepad`, versão 0.1.0.96), código aberto, licença MIT |
| Origem | <https://github.com/Nonary/libvirtualgamepad> |
| Instalado em | 2026-12-15, 20:23 (UTC−3) |
| Onde executa | Modo usuário (UMDF), sobre o Virtual HID Framework da Microsoft (`vhf.sys`) |
| Dispositivo | `ROOT\VIBESHINEVIRTUALGAMEPAD` |
| Controles criados | Steam Controller (`28DE:1302`), DualSense (`054C:0CE6`) ou DualShock 4 (`054C:09CC`) |
| Sistema | Windows 11 Pro 10.0.26300, Secure Boot ligado |
| Vanguard na data | 1.19.4-7+20261211.124248 |

O pacote traz também um driver de mouse de kernel (`VibeshineVhfMouseMapper.sys`). **Ele não foi instalado.**

### Certificado

O pacote oficial do driver é distribuído sem assinatura. Por isso, o catálogo foi assinado com um certificado
criado neste computador, adicionado a `Root` e a `TrustedPublisher`:

- Nome: `CN=g7gyro driver local`
- Impressão digital: `A83D105E0A27543CB92BD38A7603B17D4881610B`
- Uso: somente assinatura de código
- A chave privada foi apagada logo após a assinatura

### SHA-256

| Arquivo | SHA-256 |
|---|---|
| Pacote oficial (`.zip`) | `A23716E933753B9EEF8E87675C388CC326FF61C0EF943E1C1D99BA6E7E28992C` |
| `VibeshineVhfGamepad.dll` | `085DC4A750C57C09063F3CEAA1BAD3156E96F3B9A23465A34897645AE6C3F3CE` |
| `VibeshineVhfGamepad.inf` | `7D4C6B26C062BD4F5229CDA554A9AA6B9EC3DC925ED874013DAE2A3340851DF0` |
| `VibeshineVhfGamepad.cat` (após a assinatura local) | `BCDA61463041DA7BD20ABDBAFE9CDB0D02F6999723A6B0B5E9AD21DFD88FB3D3` |

## O que o programa faz e não faz

- Copia para o controle virtual os botões, os analógicos e o movimento do controle físico.
- Não lê nem altera a memória de outros programas, não injeta código e não automatiza ações.
- Não tenta se esconder do Vanguard nem interferir nele.
- O controle virtual só existe enquanto o g7gyro está em execução, com o controle físico conectado. O Windows inicia o
  serviço quando o controle conecta, e ele se encerra cerca de 10 segundos depois que o controle sai.

## Proteção para jogos da Riot

O g7gyro verifica os programas abertos uma vez por segundo. Se encontrar VALORANT, League of Legends, o Riot Client
ou `vgc.exe`, ele **desconecta** o controle virtual e não o reconecta enquanto estiverem abertos. O driver continua
instalado, mas sem nenhum controle criado.

Essa proteção foi testada em 2026-12-15 com um programa de teste de nome semelhante, e não com um jogo da Riot
aberto. Pode haver um intervalo de cerca de um segundo entre a abertura do jogo e a desconexão.

O código está em `crates/g7gyro-svc/src/pad.rs` e em `crates/win-device/src/ffi/system.rs`, e pode ser enviado se
for útil.

## Confirmações do dono da conta

Mantenha só as que forem verdadeiras:

- [ ] Nunca usei o controle virtual dentro de um jogo da Riot.
- [ ] Não uso nenhum programa de trapaça ou de automação.
- [ ] Já removi o driver e o certificado em [data].

## Como remover

Num PowerShell de administrador, na pasta do projeto:

```powershell
powershell -ExecutionPolicy Bypass -File .\scripts\virtual-pad-driver.ps1 -Action Remove
```
