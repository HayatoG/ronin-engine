# Liberação local do Ronin Forge 1.0.0

O artefato desta entrega é `dist/ronin-forge-1.0.0-macos-aarch64.tar.gz`. O arquivo de mesmo nome com o sufixo `.blake3` identifica os bytes gerados nesta máquina. O manifesto `CHECKSUMS.blake3` dentro do pacote cobre os arquivos instalados. A CLI da distribuição padrão usa CPU. A compilação opcional com GPU é exercitada separadamente. Os links de evidências abaixo usam o checkout do projeto.

## Aceite da Parte I

| Critério | Evidência |
|---|---|
| Criação e edição sem display | [Testes e demonstrações por marco](progress.md), [baú](../examples/chest/chest.forge.json), [porta](../examples/door/door.forge.json) e [herói](../examples/helmet/scale.json) |
| Preservação e recuperação | [Verificação da alteração seletiva](../.ronin/evidence/M04/helmet/verify.json), [cópia exata](exact.md), [T15 e formatos](format-matrix.md) |
| CLI e MCP pela mesma fachada | [Guia de agentes](agents.md), [T11](../crates/ronin-cli/tests/mcp.rs), [operações](../schemas) |
| Paridade de autorias e execução | [Comparação v1.0.0](../.ronin/evidence/M13/consumer/parity.json), [T16](../integrations/consumer-rust/src/tests.rs) e [T17](coordinates.md) |
| Cliente separado do editor | [Dependências runtime](../.ronin/evidence/M13/consumer/runtime-tree.txt) e [dependências authoring](../.ronin/evidence/M13/consumer/authoring-tree.txt) |
| Importação no Unity | [Seis testes sem gráficos](../.ronin/evidence/M12/unity/headless.json), [seis com Metal](../.ronin/evidence/M12/unity/summary.json) e [captura](../.ronin/evidence/M12/unity/capture.png) |
| Contrato e migração | [Manifesto v1](../schemas/manifest.v1.json), [corpus com hashes](../examples/game/checksums.json), [compatibilidade](compatibility.md) e [migração v0 para v1](../crates/ronin-forge/tests/robustness.rs) |
| Instalação independente T18 | [Arquivo promovido e testes](../.ronin/evidence/M13/package.json), [execução isolada](../.ronin/evidence/M13/offline.log) e [bibliotecas do sistema](../.ronin/evidence/M13/linked-libraries.txt) |
| Transferência formal | [Contrato, fontes e limites](engine-handoff.md), [revisão, testes F1–F6 e pendências](../.ronin/evidence/forge-handoff.json) |

## Reprodução

Na raiz com as ferramentas e dependências fixadas já disponíveis, execute os comandos a seguir. O ensaio efêmero recompila o binário, prepara os arquivos e verifica o conteúdo extraído. A construção persistente gera um arquivo novo em `dist`. A publicação aceita arquivos idênticos e recusa uma versão divergente no mesmo caminho. Para uma nova compilação use outro destino vazio.

```bash
cargo xtask package-smoke
cargo xtask package --out dist
bash tools/macos/offline-smoke.sh dist/ronin-forge-1.0.0-macos-aarch64.tar.gz
```

O ensaio adicional em macOS usa um diretório temporário, ambiente limpo e perfil de processo que proíbe rede e acesso à raiz do checkout. Ele verifica a recusa de leitura da raiz e executa as demonstrações de cópia exata, edição do capacete, preparação do baú e prévia CPU com o executável do arquivo local.

## Escopo de suporte

A execução nativa desta entrega cobre macOS arm64 no Apple M4 com 16 GiB. Linux, Windows e os exemplos PowerShell aguardam execução nos respectivos ambientes. O perfil do Unity cobre o corpus fixado e a versão de importador registrada. As [medições do preview](bench-results.md) correspondem ao Forge, sem incluir um jogo. O vértice protegido é conferido nas amostras descritas, sem garantia contínua entre elas.

O pacote permanece local. Não houve publicação, reserva de nome, assinatura de distribuição nem notarização. Antes de distribuir, o mantenedor precisa definir a licença do projeto, verificar os nomes nos canais escolhidos e rever as condições de terceiros. Veja [licenças](licenses.md), [estado da licença](../LICENSE-STATUS.md) e [avisos](../THIRD_PARTY_NOTICES.txt).
