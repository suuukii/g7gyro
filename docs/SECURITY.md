# Segurança

- **Controle:** só recebe as duas mensagens de sessão e a vibração de [PROTOCOL.md](PROTOCOL.md). Os tipos usados para
  enviar não conseguem representar outra coisa, e nada é gravado na memória dele.
- **Rede:** um único socket UDP, em `127.0.0.1`. Não há opção para abrir na rede local. Cada pedido de
  um cliente gera no máximo 4 respostas, e há no máximo 16 inscritos.
- **Controle virtual:** o serviço envia pedidos de tamanho fixo ao driver libvirtualgamepad, que executa fora do
  kernel, e não permite que ele use a identidade do `LocalSystem`. O driver aceita qualquer usuário conectado ao PC,
  então outro programa local também pode criar um controle. O pacote vem sem assinatura:
  `scripts/virtual-pad-driver.ps1` confere o SHA-256, assina o catálogo com um certificado local, apaga a chave
  privada e só então confia nele. Sem a chave, o certificado não assina mais nada.
- **Controle físico escondido:** nos modos com controle virtual, o serviço restringe ao `LocalSystem` o acesso ao
  controle de Xbox do G7 (a regra de segurança do próprio dispositivo, sem driver). Ela é gravada no Windows e
  removida com o programa fechado, em Emuladores, com o Nexus ou um jogo da Riot aberto, ao parar e ao desinstalar.
  Se o serviço falhar, ela continua até ele iniciar de novo. Regras postas por outros não são alteradas.
- **Anti-cheat da Riot:** o controle virtual é desconectado enquanto um jogo ou o cliente da Riot está aberto.
- **USB/IP** (`virtual_pad::Server`, sem uso): um socket TCP em `127.0.0.1`, para um cliente por vez. Pedidos fora do
  protocolo encerram a conexão.
- **Janela e ícone:** rodam como usuário comum e falam com o serviço por um pipe local, `\\.\pipe\g7gyro`, fechado para
  a rede. Qualquer programa do usuário conectado pode usá-lo, mas ele só aceita ver o estado (inclusive os botões), o
  modo, a sensibilidade, os botões traseiros, a calibração e um teste de vibração de 1 s. Cada pedido tem até 16 KB e passa pela mesma validação do
  arquivo. Um programa local pode prender o pipe e impedir a troca de modo; a leitura do controle continua.
- **`unsafe`:** só em `crates/win-device/src/ffi`, com `// SAFETY:` em cada bloco (o clippy exige). Os
  demais crates usam `#![forbid(unsafe_code)]`. O objeto COM, a parte mais delicada, não depende do
  Windows e tem testes de contagem de referências que rodam em qualquer sistema.
- **Entradas não confiáveis:** telemetria, pacotes DSU, capturas e configuração têm alvos em `fuzz/`.
- **Privilégios:** o serviço roda como `LocalSystem` porque o Windows só entrega a entrada do controle em
  segundo plano a essa conta (medido; ver [PROTOCOL.md](PROTOCOL.md)). O Windows o inicia quando um
  controle conecta, e usuários conectados ao PC também podem iniciá-lo; parar, alterar e remover exigem administrador. O executável, a configuração e o log ficam em `C:\Program Files\g7gyro`, que usuários comuns
  só podem ler. O serviço não lê nada do perfil do usuário. Uma falha nele teria privilégio máximo: por isso
  valem em dobro as regras acima sobre rede, `unsafe` e entradas. `--console` continua como usuário comum.
- **Privacidade:** os números de série USB são removidos no diagnóstico. O script troca a pasta do
  usuário e o nome do computador nos relatórios. As capturas contêm só a entrada do controle.

```bash
cargo deny check && cargo audit
cargo +nightly fuzz run parse_report    # também: dsu_request, config
```
