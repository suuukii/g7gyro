# Segurança

- **Controle:** só recebe as duas mensagens de sessão de [PROTOCOL.md](PROTOCOL.md). O tipo usado para
  enviar não consegue representar outra coisa.
- **Rede:** um único socket UDP, em `127.0.0.1`. Não há opção para abrir na rede local. Cada pedido de
  um cliente gera no máximo 4 respostas, e há no máximo 16 inscritos.
- **Controle virtual:** o serviço envia pedidos de tamanho fixo ao driver libvirtualgamepad, que executa fora do
  kernel, e não permite que ele use a identidade do `LocalSystem`. O driver aceita qualquer usuário conectado ao PC,
  então outro programa local também pode criar um controle. O pacote vem sem assinatura:
  `scripts/virtual-pad-driver.ps1` confere o SHA-256, assina o catálogo com um certificado local, apaga a chave
  privada e só então confia nele. Sem a chave, o certificado não assina mais nada.
- **Anti-cheat da Riot:** o controle virtual é desconectado enquanto um jogo ou o cliente da Riot está aberto.
- **USB/IP** (`virtual_pad::Server`, sem uso): um socket TCP em `127.0.0.1`, para um cliente por vez. Pedidos fora do
  protocolo encerram a conexão.
- **`unsafe`:** só em `crates/win-device/src/ffi`, com `// SAFETY:` em cada bloco (o clippy exige). Os
  demais crates usam `#![forbid(unsafe_code)]`. O objeto COM, a parte mais delicada, não depende do
  Windows e tem testes de contagem de referências que rodam em qualquer sistema.
- **Entradas não confiáveis:** telemetria, pacotes DSU, capturas e configuração têm alvos em `fuzz/`.
- **Privilégios:** o serviço roda como `LocalSystem` porque o Windows só entrega a entrada do controle em
  segundo plano a essa conta (medido; ver [PROTOCOL.md](PROTOCOL.md)). O início é manual e exige
  administrador. O executável, a configuração e o log ficam em `C:\Program Files\g7gyro`, que usuários comuns
  só podem ler. O serviço não lê nada do perfil do usuário. Uma falha nele teria privilégio máximo: por isso
  valem em dobro as regras acima sobre rede, `unsafe` e entradas. `--console` continua como usuário comum.
- **Privacidade:** os números de série USB são removidos no diagnóstico. O script troca a pasta do
  usuário e o nome do computador nos relatórios. As capturas contêm só a entrada do controle.

```bash
cargo deny check && cargo audit
cargo +nightly fuzz run parse_report    # também: dsu_request, config
```
