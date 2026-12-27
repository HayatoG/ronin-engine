# Agentes locais

Use `ronin capabilities --json` antes de abrir um jogo. A CLI avulsa e o servidor usam a mesma fachada. Para operar em vários processos use `ronin rpc` em Unix ou mantenha um processo `ronin mcp --stdio --root .` aberto. Para uma configuração local TOML com caminhos absolutos, leia result.toml de `ronin codex-config --root . --json`. O argumento `--executable /caminho/ronin` aponta para outra instalação. O comando não escreve configurações.

```sh
ronin schema batch --json
ronin schema ronin_session --json
echo '{"request_id":"init"}' | ronin rpc ronin_project --args -
ronin rpc ping
ronin rpc shutdown
ronin completions zsh
```

Obtenha project_id e revision do projeto. Envie um arquivo por comando com `ronin rpc NOME --args arquivo.json --json` ou o mesmo objeto nos arguments de tools/call. Exemplo com os placeholders ID e REV.

| Ferramenta | Campos adicionais a request_id e project_id |
| --- | --- |
| ronin_session | session_id, action open, scene e expected_revision |
| ronin_input | session_id, scenario ou frames, expected_revision |
| ronin_step | session_id, ticks de 1 a 1800, expected_revision |
| ronin_observe | session_id, cursor opcional e limit |
| ronin_capture | session_id, camera, width e height |
| ronin_session | session_id, action close, expected_revision |

```json
{"project_id":"ID","request_id":"open-01","session_id":"trial","expected_revision":"REV","action":"open"}
```

Use IDs novos. Em caso de perda de conexão, uma gravação repetida com o mesmo ID e corpo recupera o recibo persistido. Os últimos 512 recibos das operações de sessão ficam na memória do processo. A revisão do projeto muda quando se grava uma edição. Avançar o jogo preserva essa revisão. Um mundo isolado conserva a revisão carregada até uma edição direcionada ou a reabertura. O encerramento do processo descarta os mundos. O prazo padrão de inatividade é de cinco minutos. O modo `--read-only` proíbe publicar edições, criar projetos e salvar capturas. A recuperação do diário pode concluir uma gravação anterior na abertura. Uma sessão aceita até 1800 entradas pendentes. Limite de oito mundos, pedidos até 4 MiB e respostas de ferramenta até 64 KiB. Um cancelamento de avanço pode deixar ticks completos já processados. Consulte o estado antes de continuar.

Em [autoria](authoring.md) há um exemplo completo de edição. Confira os campos de qualquer outra ferramenta com `ronin schema NOME`. Para scripts desconhecidos use o [ambiente de testes com isolamento](../sdk/README.md).
