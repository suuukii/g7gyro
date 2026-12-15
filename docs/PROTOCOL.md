# Protocolo

O que se sabe do protocolo e de onde veio cada informação. No controle do projeto, só as identidades USB
foram observadas até agora (relatórios em `reports/`); a coluna "Evidência" diz em que controle foi observado.

## Identidades USB (VID `3537`)

| PID | O que é | Evidência | g7gyro |
|---|---|---|---|
| `105D` | ZZZ no cabo | dono de uma ZZZ, firmware 6.31 (gamesir-linux-tools #56) | suportado |
| `105E` | ZZZ no dongle | o mesmo dono, dongle 6.11; controle do projeto, rev. 6.15 (`2026-12-15_0053_all`) | suportado |
| `100A` | perfil ativo com tecla de teclado/mouse **ou** 1000 Hz | g7ctl, em outra edição | explica como sair |
| `105F` | provável equivalente ao `100A` na ZZZ | visto no PC do projeto; interfaces XUSB + HID | explica como sair |
| `6700`, `6701` | modo de jogo HID, sem canal de movimento | `6701` no controle do projeto (rev. 6.15); cabo = `6700`, dongle = `6701`, firmware 2.55 de outra edição (gamesir-linux-tools #88) | explica como sair |
| `1022` | nativo, sem protocolo vendor | g7ctl | explica como sair |

- `100A` não é um "modo": aparece quando o perfil onboard ativo usa teclado/mouse ou 1000 Hz. Trocar de
  perfil basta. O handshake `"gamesirapp"` também tira o controle desse estado, mas o reenumera no USB.
  O g7gyro não o envia; `105D`/`105E` não precisam dele, segundo as observações em `109B` e `1004`.
- O PC do projeto já registrou `105D` e `105E` com a interface do driver GIP
  (`020BC73C-0DCA-4EE3-96D5-AB006ADA5938`), então a ZZZ também expõe o modo certo no Windows.
- `6700`/`6701`: na outra edição, um perfil ativo com tecla de teclado leva o dongle para `6701`, e lá
  nem o heartbeat nem o `"gamesirapp"` tiveram resposta. Com o firmware 2.55, o controle também saía de
  `109B` sozinho ao ser iniciado pelo driver do Linux. Na ZZZ do projeto, trocar o
  perfil onboard bastou: `6701` → `105E` em cerca de 1 s, e ficou estável (`2026-12-15_0052_all`).
- ⚠️ **SHARE + MENU não é uma simples troca de modo.** Segundo o g7ctl, apaga os remapeamentos de
  teclado/mouse do perfil ativo e da camada Shift. O g7gyro nunca pede isso sem avisar.

## Como o canal é aberto no Windows

O G7 InputBridge atual **não usa o GameInput** para a telemetria; usa
`Windows.Gaming.Input.Custom`, que já vem no Windows. O g7gyro faz o mesmo:

1. Registra uma fábrica para a interface GIP `082E402C-07DF-45E1-A5AB-A3127AF197B5` (IGamepad). Se o
   Windows não a chamar em 3 s, tenta também o registro por VID/PID (reserva nossa, não testada).
2. O Windows chama `CreateGameController` e espera um objeto com a interface **não documentada**
   `IGipAggregation` (`06E58977-7684-4DC5-BAD1-CDA52A4AA06D`), que recebe o controle "externo" em
   `SetOuter`.
3. Depois disso, entrega as mensagens GIP em `IGipGameControllerInputSink::OnMessageReceived` e aceita
   comandos em `GipGameControllerProvider::SendMessage`.

O driver Xbox e a autenticação continuam com o Windows. O risco é o passo 2 mudar numa atualização.

## Sessão (tudo o que o g7gyro envia)

| Mensagem | Classe / id | Dados | Quando |
|---|---|---|---|
| Início | Command / `0F` | `F2` | ao abrir; de novo se a telemetria parar por 1 s (esperas de 1, 2, 4, 8, 8 s) |
| Heartbeat | Command / `0F` | `F2 00` | a cada 250 ms (o Nexus usa ~316 ms) |

Sem heartbeat, o controle encerra a sessão sozinho. O tipo `SessionMessage` só tem esses dois valores,
então comandos de configuração (`03`, `04`...) não podem ser enviados nem por engano.

Abrir e fechar sessões em sequência pode travar o firmware (g7ctl). Por isso há uma pausa de 5 s antes
de reabrir depois de uma falha.

## Telemetria (id `10`)

Chega como Command / `10`, com 60 bytes; a posição abaixo é a do pacote USB, que tem 4 bytes a mais no
início. O primeiro byte de dados (4) é `E0`; outros valores são respostas a consultas.

| Posição | Conteúdo |
|---|---|
| 5–8 | LX, LY, RX, RY **processados** (centro `80`, 0 = esquerda/cima) |
| 9–11 | botões **processados** (depois dos remapeamentos onboard) |
| 12–13 | LT, RT processados |
| 17–22 | gyro X, Y, Z (`i16` LE) |
| 23–28 | acelerômetro X, Y, Z (`i16` LE) |
| 32, 33 | carregando (bit 0), bateria em % |
| 51–54 | analógicos brutos |
| 55–58 | botões brutos; 57 e 58 incluem L4, R4, L5 e R5 |
| 59–60 | gatilhos brutos |

Botões: byte 9/55 = direcional no nibble baixo (0 = cima, sentido horário, `F` = solto), X `10`, A `20`,
B `40`, Y `80`. Byte 10/56 = LB, RB, LT, RT, View, Menu, L3, R3, do bit 0 ao 7. Byte 11/57 = Xbox `01`,
Share `02`, L4 `08`, R4 `10`. Byte 58 = L5 `01`, R5 `02`.

As saídas usam os valores processados, para respeitar o perfil do Nexus. A ativação do gyro usa o botão
físico.

## Escala e eixos

| Item | Valor padrão | Origem |
|---|---|---|
| Gyro | 14,29 contagens/°/s | InputBridge, medido em outra edição (o g7motion diz 16) |
| Inclinação do gyro | 8,1° em torno de X | InputBridge |
| Acelerômetro | 8192 contagens/g | InputBridge, g7ctl |
| Eixos | X arfagem, Y guinada, Z rolagem, como no DS4 | InputBridge |

Dentro do g7gyro, tudo segue a convenção do SDL: X para a direita, Y para cima, Z para o jogador,
rotações pela regra da mão direita. Em repouso na mesa, Y = +1 g. Na saída DSU: aceleração
`(-x, -y, -z)` e gyro `(x, -y, -z)`. Os sinais foram derivados do cliente do Dolphin e conferem com o
mapeamento do sc2dsu para o Eden/Yuzu.

## O que o relatório de teste vai responder

- Os botões chegam ao Windows (XInput) durante a sessão? O InputBridge indica que sim, pois o driver
  Xbox continua ativo.
- **Entrada em segundo plano.** Num console comum, o Windows chamou a factory com a `105E` e aceitou os
  envios, mas não entregou nenhuma mensagem, nem a de botões (`2026-12-15_0053_all`). Causa provável: o
  `Windows.Gaming.Input` só entrega entrada ao processo dono da janela em foco, e a do console é do
  terminal. O G7Bridge documenta duas exceções: `LocalSystem`, ou administrador com Modo Desenvolvedor.
  O `g7gyro-diag` agora abre uma janela própria e mede os dois casos (com e sem foco).
- Eixos, escala, taxa real, retorno ao normal e convivência com o Nexus.
