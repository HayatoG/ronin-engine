# Referência da linha de comando

O SDK instala `ronin` para criação e testes, e `ronin-player` para rodar o jogo. Comece pelo [guia de cinco minutos](quickstart.md) ou pelo [roteiro para agentes](agent-start.md). Rode os exemplos no Terminal, na raiz de uma cópia de trabalho. A pasta do projeto contém `ronin.toml`. Esta referência usa colchetes para argumentos opcionais e maiúsculas para valores a substituir.

## Como pedir ajuda e interpretar respostas

Use `ronin --version` ou `-V` para conferir a instalação. Consulte `ronin --help`, `ronin help COMANDO` ou acrescente `-h` a qualquer subcomando. A opção global `--root DIR` escolhe o projeto, por padrão a pasta atual. Arquivos de entrada e saída relativos são resolvidos pelo diretório de execução. Os destinos de `new` e `example copy` ficam sob a raiz indicada quando o caminho é relativo. Use caminhos absolutos entre aspas para evitar ambiguidade.

`--json` compacta a resposta. Sem a opção, a CLI usa JSON indentado. Ajuda, versão, completamentos e o fluxo MCP têm formatos próprios. Um relatório normal inclui `schema_version`, `ok`, `code`, `revision`, `diagnostics`, `changed`, `artifacts`, `metrics` e `unverified`. Confira também `result` quando presente. A revisão se refere ao objeto consultado. Use a de `check` para editar o projeto. O limite usual de resposta é 64 KiB. Paginação usa `--offset N` a partir de zero e `--limit N` entre 1 e 100, com padrão 20. Continue a partir de `next_offset`.

| Saída de `ronin` | Significado e ação |
| --- | --- |
| 0 | Operação concluída. Confira resultados e itens sem verificação. |
| 2 | Uso, entrada, esquema ou lote inválido. Confira a ajuda e o schema. |
| 3 | Capacidade ou versão incompatível. Confira a instalação, o perfil e a gravação. |
| 4 | Validação ou asserção falhou. Veja `diagnostics` e o estado final. |
| 5 | Conflito, revisão antiga ou ID reutilizado. Consulte novamente e refaça o plano. |
| 6 | Limite, tempo, cancelamento ou erro de acesso. Reduza o escopo e verifique a pasta. |
| 7 | Erro interno. Preserve o comando, versão e entrada mínima. |

## Descoberta e transporte

| Comando | Argumentos e resultado |
| --- | --- |
| `ronin capabilities` | Lista comandos, perfis, componentes, ferramentas, modelos e limites. |
| `ronin schema` | `NOME` devolve um JSON Schema. Aceita `assets`, `batch`, `distribution`, `input`, `job`, `prefab`, `project`, `replay`, `scenario`, `scene`, `sdk`, `tools` ou uma ferramenta como `ronin_session`. |
| `ronin completions` | `SHELL` escreve sugestões para `bash`, `elvish`, `fish`, `powershell` ou `zsh` na saída padrão. |
| `ronin codex-config` | `[--executable CAMINHO]` retorna em `result.toml` uma configuração MCP com caminhos absolutos. Não grava configurações. |
| `ronin mcp` | `--stdio [--read-only]` serve o cliente pela entrada e saída padrão até fechar a entrada. |
| `ronin rpc` | `FERRAMENTA [--args ARQUIVO] [--read-only]` chama o serviço local persistente em Unix. Use `--args -` para ler JSON da entrada padrão. `ping` consulta o serviço e `shutdown` encerra a sessão. |

Prefira um processo MCP ou uma sessão RPC para conservar mundos entre pedidos. O modo de leitura impede novas publicações de edições, projetos e capturas. O diário pode concluir uma gravação pendente. Consulte [sessões e limites](agents.md).

## Projetos e publicação local

O grupo `ronin example` oferece uma cópia pronta para edição. Para usar outro jogo incluído, siga as [instruções do kit](kit.md).

| Comando | Argumentos e resultado |
| --- | --- |
| `ronin new` | `DIRETÓRIO [--template MODELO]` cria um projeto em destino novo. O padrão `empty` usa Rust. `third-person` traz uma cena jogável com TypeScript. `courtyard` prepara o Santuário. |
| `ronin example copy` | `shrine --out DIRETÓRIO` cria uma cópia do Santuário com o ID derivado do destino. Use um diretório novo chamado `courtyard` para preservar o ID original. |
| `ronin check` | Valida arquivos, scripts, cenas, referências e assets. Devolve `result.project_id` e a revisão. |
| `ronin inspect` | `[--scene CENA] [--entity ID] [--offset N] [--limit N]` consulta o estado inicial. Sem projeto nem cena usa a simulação de referência e aceita `--seed N`. Use `--component TIPO` sozinho para consultar a definição de um componente. |
| `ronin compile` | Verifica tipos e recompila o script. Para erros de ferramentas, confirme Node no PATH e o SDK completo. |
| `ronin sandbox` | `--scenario NOME` roda um cenário já compilado em processo local restrito no macOS. |
| `ronin preview` | `--out DIRETÓRIO [--scenario NOME]` prepara uma versão de desenvolvimento com fontes e entradas verificadas. O padrão é `complete_run`. Use `walk` no modelo em terceira pessoa. |
| `ronin build` | `--release --out DIRETÓRIO [--target host] [--game-version X.Y.Z]` monta o jogo local para o host. A versão do jogo começa em `1.0.0`. Escolha pasta nova ou vazia. Dentro do projeto use `dist` ou uma subpasta. |

Para a entrega do jogo copie a pasta inteira, com o player, `Content` e os arquivos de integridade e licença. Consulte [pacotes](package.md).

## Edição e Forge

Os comandos de lote aceitam um arquivo JSON ou `--batch -` para entrada padrão. Consulte `ronin schema batch --json`. Guarde o ID do projeto, a revisão esperada e um `request_id` único por alteração. Repita o mesmo pedido com o mesmo ID e conteúdo para recuperar um recibo. O grupo `ronin forge` usa a biblioteca de autoria do SDK.

| Comando | Argumentos e resultado |
| --- | --- |
| `ronin plan` | `--batch ARQUIVO` valida em uma cópia privada. Confira `result.changed` e `result.proposed_revision`. |
| `ronin apply` | `--batch ARQUIVO` publica o lote na revisão esperada. Compare o resultado com o plano. |
| `ronin reconcile` | `--left A.json --right B.json --request-id ID` analisa duas propostas sobre a mesma base. Revise os conflitos antes de publicar. |
| `ronin undo` | `--expected-revision REV --request-id ID` desfaz a última edição registrada. |
| `ronin redo` | `--expected-revision REV --request-id ID` reaplica a última edição desfeita. |
| `ronin forge inspect` | `--asset ID [--offset N] [--limit N] [--recipe]` mostra revisão, parâmetros, nós e operações habilitadas. `--recipe` inclui a receita completa e pode superar o limite usual da resposta. |
| `ronin forge apply` | `--batch ARQUIVO` executa um lote de autoria de assets e vínculos. Para combinar com edições de cena use `ronin apply`. |

Um asset pode aparecer em várias entidades. Verifique o escopo do vínculo antes de aplicar. Consulte [autoria](authoring.md) e [conciliação](reconcile.md).

## Simulação, regressões e tarefas locais

Uma cena descreve o mundo. Um cenário em `tests/` escolhe a cena, a seed, os controles e as expectativas. Informe o nome do cenário sem a extensão. A simulação avança a 60 ticks por segundo. Os comandos abaixo rodam sem janela, com exceção do modo de perfil de desktop.

| Comando | Argumentos e resultado |
| --- | --- |
| `ronin simulate` | `--scenario NOME [--seed N] [--headless]` roda o cenário do projeto. Sem `--scenario`, `[--ticks N] [--seed N] [--input ARQUIVO] [--headless]` roda a simulação de referência, mesmo dentro de um projeto. Os padrões da referência são 60 ticks e seed 48291. |
| `ronin test` | `--scenario NOME [--seed N] [--headless]` verifica as expectativas. Para regressões em lote use `--suite regression` e opcionalmente filtre pelo cenário. |
| `ronin job create` | `--scenario NOME --out ARQUIVO [--seed N] [--timeout-ms N]` grava a especificação de execução com hashes e prazo padrão de 30000 ms. |
| `ronin job run` | `--job ARQUIVO --out DIRETÓRIO` verifica as entradas e executa o trabalho em processo isolado. |
| `ronin profile` | `--scenario NOME [--mode MODO] [--quick] [--compare RELATÓRIO] [--out ARQUIVO]` mede o cenário. Modos disponíveis são `headless` por padrão, `desktop` e `offscreen`. |

- Em `test --suite regression`, `--seed N` inicia a sequência e `--seeds N` define quantas seeds por cenário, por padrão uma. `--mutate` perturba as entradas. `--workers N` usa de 1 a 32 processos, por padrão 4. `--memory-mib N` informa o orçamento, por padrão 2048 MiB. `--timeout-ms N` limita cada caso de 1 a 600000 ms, com padrão 30000. `--out DIRETÓRIO` escolhe o destino. Há um limite de 10000 casos por lote.
- Em `simulate --input` o arquivo de até 16 MiB contém entradas esparsas como `[{"tick":1,"frame":{"movement":[0,1]}}]`. Informe um objeto por tick modificado, sem repetições. Ticks ausentes recebem entrada neutra. A referência aceita até 1000000 ticks.
- No perfil com renderização use `--width N`, `--height N` e `--no-shadows`. `--no-readback` permite um controle de desktop sem ler os tempos da GPU. `--quick` encurta a amostra. Compare apenas a mesma carga e equipamento. Consulte [perfil de execução](profiling.md) para os cenários sintéticos `empty`, `chests_256` e `hot_swap`.
- O grupo `ronin job` prepara e executa tarefas locais a partir de projetos confiáveis. Consulte [tarefas isoladas](jobs.md).

## Jogar e salvar

`ronin play` inicia a cena de entrada do projeto. Escolha `--scene CENA` ou `--scenario NOME` para carregar outro ponto de partida. A opção `--camera NOME` escolhe a vista. No jogo instalado execute `./ronin-player`. A opção `--root DIRETÓRIO` do player aponta para o conteúdo do jogo. No pacote selado o player sempre verifica a instalação vizinha e exige a pasta `Content` correspondente.

Os dois executáveis aceitam os controles abaixo ao jogar.

| Opções | Efeito |
| --- | --- |
| `--seed N`, `--scene CENA`, `--width N`, `--height N`, `--no-shadows` | Mudam a seed, a cena, a resolução ou as sombras. A resolução inicial é 1280 × 720. |
| `--inputs ARQUIVO` | Lê um vetor JSON de `InputFrame`, um por tick, como `[{},{"movement":[0,1],"look":[0,0],"held":["interact"]}]`. Use esta fonte de entradas separadamente de `--scenario`. |
| `--headless`, `--frames N`, `--auto-start` | Executam sem dispositivos, limitam a duração ou pulam a tela inicial. `frames` conta quadros apresentados na janela e ticks na execução sem janela. |
| `--silent`, `--effects-volume F`, `--ui-volume F`, `--ui-scale F` | Desativam a saída de áudio, ajustam os volumes de 0 a 1 ou a escala da interface de 0,5 a 2. Padrões de volume 0,8 e 0,65, escala 1. |
| `--save ARQUIVO`, `--load`, `--save-at N` | Escolhem o save, carregam o estado salvo ou gravam no tick indicado. Use caminhos externos ao pacote. |
| `--record ARQUIVO`, `--mark-at N` | Gravam a partir do início e inserem marcador após o tick. Escolha um tick para o marcador. Na janela, pressione F8 para inserir outros. Comece sem carregar um save. |
| `--expect-victory` | Exige vitória ao final da execução automatizada. |

O player aceita `--json` para automação e tem saída própria. Em falha de execução retorna 1 e informa `error`. Para validar as expectativas de um cenário do projeto, use `ronin test`.

## Gravar e diagnosticar

| Comando | Argumentos e resultado |
| --- | --- |
| `ronin record` | `--scenario NOME --out ARQUIVO [--mark-at TICK]` grava entradas e digests sem abrir dispositivos. É possível repetir os marcadores. |
| `ronin replay` | `ARQUIVO [--seek TICK] [--context N]` reproduz até o tick desejado ou o final. Em vez do tick use `--marker ÍNDICE` para selecionar um marcador a partir de zero. |

O tick 0 representa a origem. Os controles começam no tick 1. `--context N` pede uma janela com até 120 ticks anteriores, sujeita ao limite de resposta. Essa consulta exige a revisão original. A reprodução estrita verifica os digests desde o início.

- Para trocar uma entrada, use `ronin replay A.json --seek 184 --branch entrada.json --out B.json`. O arquivo de entrada contém um único `InputFrame`. `{}` é neutro.
- Para comparar, use `ronin replay A.json --compare B.json`. `--reduced DIRETÓRIO` grava prefixos até a primeira divergência. `--cross-revision` permite a análise entre revisões. Para outro projeto acrescente `--other-root DIRETÓRIO` com essa opção.
- Preserve os dados, configuração, perfil e versão originais para certificar uma reprodução. Consulte [diagnóstico de partidas](replay.md).

## Imagens e observação

`capture`, `observe` e `sheet` aceitam a cena de entrada, `--scene CENA` ou `--scenario NOME`, com `--seed N` opcional. Use `--replay ARQUIVO` no lugar da seleção de cena, cenário e seed para verificar uma gravação. A origem é o tick 0.

A opção `--camera NOME` aceita `player` por padrão, seu alias `player_camera`, `top`, `isometric`, `overview` e `orthographic`. A vista livre pede `--camera free --eye=0,1.6,-1.5 --target=0,0.58,-6`, em metros. Ajuste `--width N`, `--height N` e `--no-shadows` para repetir um enquadramento.

| Comando | Argumentos e resultado |
| --- | --- |
| `ronin capture` | `--out IMAGEM.png [--tick TICK] [--no-ui]` grava cor, IDs, profundidade e metadados da câmera. Preserve todos os arquivos vizinhos. |
| `ronin observe` | `[--tick TICK] [--entity ID] [--gpu] [--region CAIXA] [--offset N] [--limit N]` devolve observações geométricas. `--gpu` verifica os pixels visíveis por ID. `--region=-1,0,-2,2,3,1` filtra as origens em uma caixa de mínimo e máximo XYZ. |
| `ronin sheet` | `--ticks 0,60,120 --out FOLHA.png [--columns N] [--no-ui]` reúne de 1 a 64 ticks crescentes em 1 a 16 colunas, por padrão 2. |
| `ronin diff` | `ANTES.png DEPOIS.png [--entity ID]` compara capturas da mesma câmera e tamanho. Confira `result.comparison.changed`. |

Se a GPU estiver indisponível, use `observe` sem `--gpu` para verificar posição, enquadramento e folgas. Para avaliar pixels e oclusão visível, repita a captura em máquina com GPU. Consulte [observação](observation.md).
