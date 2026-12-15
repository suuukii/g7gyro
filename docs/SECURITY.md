# Segurança

- **Controle:** só recebe as duas mensagens de sessão de [PROTOCOL.md](PROTOCOL.md). O tipo usado para
  enviar não consegue representar outra coisa.
- **Rede:** um único socket UDP, em `127.0.0.1`. Não há opção para abrir na rede local. Cada pedido de
  um cliente gera no máximo 4 respostas, e há no máximo 16 inscritos.
- **`unsafe`:** só em `crates/win-device/src/ffi`, com `// SAFETY:` em cada bloco (o clippy exige). Os
  demais crates usam `#![forbid(unsafe_code)]`. O objeto COM, a parte mais delicada, não depende do
  Windows e tem testes de contagem de referências que rodam em qualquer sistema.
- **Entradas não confiáveis:** telemetria, pacotes DSU, capturas e configuração têm alvos em `fuzz/`.
- **Privilégios:** hoje o programa roda no console, como usuário comum. A conta do serviço será decidida
  na fase 5.
- **Privacidade:** os números de série USB são removidos no diagnóstico. O script troca a pasta do
  usuário e o nome do computador nos relatórios. As capturas contêm só a entrada do controle.

```bash
cargo deny check && cargo audit
cargo +nightly fuzz run parse_report    # também: dsu_request, config
```
