# Ronin Engine 1.0.0-rc.1 · Entrega local

Em 27 de dezembro de 2026 o candidato para **macOS arm64** reuniu dois jogos em versão 1.0.0 e o SDK de criação. O player roda offline. O agente de criação usa o SDK, que incorpora a biblioteca Rust do [Ronin Forge 1.0.0](../../docs/release.md). Os dois planos estão preservados na raiz do projeto. A [sequência de validações](progress.md) registra o resultado dos testes por marco e a confirmação final de E17.

## Como abrir

A partir de `engine/`, execute `./dist/Santuario/ronin-player` para [recuperar o selo](../../.ronin/evidence/E17/courtyard/play.png) ou `./dist/Lanternas/ronin-player` para [recolher as três lanternas](../../.ronin/evidence/E17/lanterns/play.png). Enter inicia, WASD movimenta, o mouse gira a câmera, E interage, Esc abre o menu e R reinicia. Preserve cada pasta inteira. Para usar a ferramenta, abra o [guia inicial](quickstart.md), o [guia de agentes](agent-start.md), a [CLI](cli.md) e o [SDK TypeScript v1](../sdk/README.md).

A pasta `engine/dist/` contém os diretórios extraídos, os três arquivos, os checksums correspondentes e `release.json`. O pacote do Forge fica em `dist/` na raiz. O Git preserva os fontes, a [lista de arquivos de entrega](../../.ronin/evidence/E17/release.json) e as provas. As pastas geradas ficam no disco local.

| Arquivo tar.gz | Bytes | BLAKE3 |
|---|---:|---|
| Santuario-1.0.0-rc.1-macos-aarch64 | 6.392.175 | `b2a4cfde8f78ce97be78046c1c2481037e2f6f0c0e28258524c10287b99a5177` |
| Lanternas-1.0.0-rc.1-macos-aarch64 | 6.481.004 | `ba11d9b584c01bfb3589c054cab5575c39c4cde39f4591cdae7a8feffc3d1428` |
| RoninSDK-1.0.0-rc.1-macos-aarch64 | 25.235.150 | `fa39a300cd4359e771953269c4c64cdc0da76898aea82d1f9a9d0997b390479c` |
| ronin-forge-1.0.0-macos-aarch64 | 3.083.143 | `50e59ee43b34e24f8d45f2c60630e0514d44e4a818a34efa4075c6b0f562d943` |

| Componente | BLAKE3 do manifesto ou executável |
|---|---|
| Manifesto do Santuário | `7a5f5389f528a79d644da88d2e10ace09cf70943285b461ac5a0d08f482380f6` |
| Manifesto da Vigília | `56fa3c49d96686f93aaf43c011c39e739ac4e50bc5ba46b6093d8f4c38dc1471` |
| Manifesto do SDK | `cc3053912f75a196193fd3a3a75d256f51da284860ce1bd282f7fb56e3798bba` |
| ronin | `bd3cc830fd4ed77889aba3e37157ddc3016ebe91ed79df78e2929560ee06ffb4` |
| ronin-player | `f7fbd0592a02da86f7969b995ef2cb192f631e4496b925eb750ee2c2726f4004` |

## Ambientes e resultados

Mac16,12 com Apple M4, 16 GiB, macOS 27.3.1, Metal e alimentação externa. Rust 1.98.1, Node 26.15.1, TypeScript 5.9.3, esbuild 0.25.12 e QuickJS via rquickjs 0.15.0. A geração dos avisos requer Python 3.11 ou posterior. Apenas o desenvolvimento e a autoria usam essas ferramentas externas.

O [ensaio dos arquivos entregues](../../.ronin/evidence/E17/installed.json) extraiu tudo em caminho novo com espaços e Unicode. Cada jogo venceu com as mesmas entradas e o mesmo estado final em CPU e na janela Metal. A reprodução estrita com o SDK conferiu separadamente a identidade do projeto de autoria. A versão instalada inclui só a cena inicial, seus recursos e o script compilado. A identidade da cena distribuída pode diferir daquela de autoria.

| Partida | Recursos e entidades | Ticks | Entrada, reprodução e prova visual |
|---|---|---:|---|
| Santuário do Ronin | 8 recursos, 11 entidades | 360 | [Replay](../../.ronin/evidence/E17/courtyard/victory.replay.json) · [Metal e áudio](../../.ronin/evidence/E17/courtyard/run.json) |
| A Vigília das Lanternas | 11 recursos, 34 entidades | 356 | [Replay](../../.ronin/evidence/E17/lanterns/victory.replay.json) · [Metal e áudio](../../.ronin/evidence/E17/lanterns/run.json) |

Cada partida de autoria usou a saída CPAL estéreo a 48 kHz com volume zero, 17 eventos espaciais por jogo e nenhuma duplicação ou perda. A prova externa desligou o áudio e restringiu a escrita nos pacotes, o acesso ao checkout e a rede. O PATH do player ficou vazio e o HOME temporário usou a conta macOS existente. O SDK usou Node. O [ensaio de instalação](package-test.md) cobre também save, atualização de versão e tentativas de executar dados alterados.

## Matriz de regressão

A tabela liga cada risco a um teste ou evidência. E17 repetiu a validação do contrato, as suítes do workspace e os testes de integração indicados no [registro final](progress.md). A [regressão da versão de entrega](../../.ronin/evidence/E17/regression.json) aprovou os 300 casos em 100 seeds no Santuário. O resumo completo coincidiu entre o exemplo extraído do SDK e o projeto recriado com `example copy shrine`. A [campanha adicional de E14](../../.ronin/evidence/E14/mutation.json) variou os controles em 72 casos e distinguiu 38 aprovações, 12 derrotas válidas e 22 suspeitas reproduzidas.

| ID | O que foi verificado | Prova |
|---|---|---|
| R01 | F1–F6 aprovadas antes de E00, cursor e recusa de prova vencida | [Transferência](../../.ronin/evidence/forge-handoff.json) · [testes do cursor](../../.ronin/evidence/E17/continuity.log) · [consumo atual](../../.ronin/evidence/E17/forge.json) |
| R02 | Baú, portas e herói, erro máximo zero entre autoria e disco no consumidor externo | [Comparativo](../../.ronin/evidence/E17/consumer/parity.json) · [12 casos GLB](../../.ronin/evidence/E17/validator.json) |
| R03 | Remoção de uma parte referenciada conserva a revisão ativa | [Troca de recurso](../../.ronin/evidence/E17/swap.json) |
| R04 | Dez trajetórias de 3.600 ticks idênticas no mesmo ambiente | [Simulação](../../.ronin/evidence/E02/headless.json) |
| R05 | IDs, variantes e substituições preservados na reabertura | [Projeto](../../.ronin/evidence/E03/project.json) · [edição e undo](../../.ronin/evidence/E17/docs.json) |
| R06 | Porta trancada, contato e interação fora de alcance | [Jornada](../../.ronin/evidence/E17/test-journey.json) |
| R07 | Cápsula com margem requer 0,74 m. Bloqueio em 0,65 m e passagem em 0,90 m | [Teste protegido](../../.ronin/evidence/E17/door/proof.json) |
| R08 | Cor, profundidade, mapa de IDs, resize e erro sem adaptador | [Renderização](../../.ronin/evidence/E05/render.json) · [testes nativos](../../.ronin/evidence/E17/native.log) |
| R09 | Poses amostradas, morph, skin e acessórios comparados ao Forge | [Animação](../../.ronin/evidence/E17/test-animation.json) |
| R10 | Recarga e repetição preservam o selo único | [Player](../../.ronin/evidence/E17/test-desktop.json) · [retomada](../../.ronin/evidence/E17/test-resume.json) |
| R11 | Erro de compilação, loop, migração inválida e excesso de pilha tratados | [Script](../../.ronin/evidence/E17/test-script.json) · [VM](../../.ronin/evidence/E17/stack-after.log) |
| R12 | Erro intermediário, falha de upload, undo e redo respeitam a revisão | [Autoria](../../.ronin/evidence/E17/test-authoring.json) · [conflitos](../../.ronin/evidence/E17/test-reconcile.json) |
| R13 | CLI e MCP produziram o mesmo efeito, erro e diff | [Cliente](../../.ronin/evidence/E10/client.json) · [build pelo protocolo](../../.ronin/evidence/E16/protocol.json) |
| R14 | Jogo de E11 criado por agente, 47 operações e quatro lotes reproduzidos | [Criação](../../.ronin/evidence/E17/test-creation.json) · [janela](../../.ronin/evidence/E17/test-creation-desktop.json) |
| R15 | Divergência localizada no tick 184, identidade incompatível rejeitada | [Replay](../../.ronin/evidence/E17/test-replay.json) |
| R16 | Parede, alvo distante e alvo fora da câmera distinguidos | [Mapa de IDs e consultas](../../.ronin/evidence/E17/test-spatial.json) |
| R17 | Correção confinada à porta e derivados, primeiro desvio no tick 137, selo no 248, vitória no 322 | [Antes e depois](../../.ronin/evidence/E17/door/proof.json) · [proteções](../../.ronin/evidence/E17/door/protected.json) |
| R18 | Dois trabalhos equivalentes concluídos apesar de cancelamento, timeout e falha deliberada | [Trabalhos isolados](../../.ronin/evidence/E17/test-jobs.json) |
| R19 | Player sem Forge de autoria, MCP ou cadeia de desenvolvimento. Arquivo ausente e corrupção detectados | [Prova do pacote](../../.ronin/evidence/E16/package.json) · [entrega extraída](../../.ronin/evidence/E17/installed.json) |
| R20 | Novo agente partiu do pedido e do kit, chegou à build e repetiu o manifesto | [Roteiro de reprodução](challenge.md) · [35 asserções](../../.ronin/evidence/E17/challenge/lanterns/evidence/verified.json) |

## Desempenho

A [série CPU do SDK final](../../.ronin/evidence/E17/headless.json) mediu 7.200 ticks do Pátio em 20 jornadas após aquecimento. Foram 11.447 ticks/s e p95 de 0,096 ms por tick, com o digest final da partida gravada. A medição não inclui GPU, janela ou áudio.

O [perfil do SDK final em Metal](../../.ronin/evidence/E17/desktop.json) usou o projeto criado com `example copy shrine`, sombras habilitadas, 1280 × 720, apresentação FIFO e leitura de timestamps da GPU desligada. Após 30 s de aquecimento, as três janelas de 60 s apresentaram 10.801 quadros, sem atraso acumulado da simulação. Os intervalos p50, p95 e p99 foram 16,70, **17,55** e 17,97 ms. O p95 por janela foi 17,53, 17,54 e 17,59 ms. A CPU registrou p95 de 4,93 ms e a espera para adquirir a superfície teve média de 12,45 ms. O pico de memória residente amostrado foi 119,3 MiB. O comparador não detectou aumento superior a 20% nos indicadores de controle.

Antes de corrigir a cópia do exemplo, o [mesmo ensaio gráfico](../../.ronin/evidence/E17/desktop-precopy.json) usou os arquivos do Pátio extraídos diretamente do SDK. O p95 medido foi 17,53 ms. A [série de CPU anterior](../../.ronin/evidence/E17/headless-precopy.json) registrou 11.534 ticks/s. Não atribuímos a pequena diferença entre execuções à mudança no comando de cópia.

Os [ensaios de E15](performance-results.md) incluem cena vazia, 256 baús, trocas repetidas de recurso e apresentação do jogo. Na janela a 1280 × 720, a mediana de 16,72 ms com leitura de timestamps veio acompanhada de p95 de 19,78 ms. O controle posterior sem leitura mediu p95 de 17,50 ms. A aquisição da superfície foi a principal espera no controle. A meta por quadro a 60 Hz é de 16,67 ms. A média próxima de 60 FPS não garante esse prazo a cada quadro.

Dois processos perderam acesso ao diretório de trabalho no SSD externo, um na troca de recurso de E15 e outro na primeira medição de janela de E17. O repositório passou em `git fsck --full --no-dangling` e os quatro arquivos passaram em `b3sum --check`. As tentativas incompletas ficaram fora dos resultados. Repetimos essas cargas no armazenamento interno com cópias dos mesmos executáveis e exemplos.

## Falhas corrigidas e limites

- Na repetição de E17 o player de depuração falhou por [excesso de pilha](../../.ronin/evidence/E17/script-first.log). O tamanho das chamadas Rust afetava o limite de JavaScript. A [correção](adr/0005-scripting.md) mede a pilha a cada entrada da VM e usa uma travessia iterativa para JSON. O limite continua em 256 KiB. Os nove testes da VM passaram. A troca alterou o identificador da build. Ao regravar os replays dos dois jogos, todas as entradas e todos os digests por tick coincidiram com os anteriores.
- A cópia otimizada do Santuário gerava novamente o GLB do personagem. O [comparativo](../../.ronin/evidence/E17/copy-diff.json) encontrou 3.012 componentes de ponto flutuante diferentes e o [replay recusou a revisão](../../.ronin/evidence/E17/copy-before.json). O comando agora usa a fonte original do personagem e o Forge prepara a cópia. A [partida em modo estrito](../../.ronin/evidence/E17/copy-after.json) passou. Para preservar o ID use o destino `courtyard`. O [teste de cópia](../../.ronin/evidence/E17/template.log) confere os bytes dos dez recursos.
- A primeira criação em E11 usou um complemento da referência pública de sons fornecido pela coordenação. O agente removeu um material sem uso após o erro do primeiro lote. Na repetição de E17 outro agente recebeu o pedido e o SDK instalado. Em ambos os casos houve zero edições humanas nos jogos. A aprovação de confiança da pasta para as sessões de revisão do Cairina foi uma intervenção de ambiente. A validação usou entradas geradas, clique simulado no reinício e testes sintéticos de controle. Faltam ensaios com controle físico e avaliação humana de jogabilidade e áudio.
- O suporte validado se limita ao host acima. Linux, Windows, macOS Intel e outras GPUs aguardam execução própria. O RPC persistente depende de sockets Unix. O sandbox local verificado exige macOS. O empacotamento de jogos cobre o caminho TypeScript. Consulte [limitações](limitations.md), [dependências](dependencies.md) e [migrações](migrations.md).
- Essa montagem antecede a adoção de [MIT ou Apache-2.0](../../LICENSE-STATUS.md). Os inventários deste ensaio registraram 16 atribuições suplementares para revisão. Para distribuir uma nova versão, refaça os pacotes e confira a [lista de abertura](../../docs/open-source.md). Os checksums conferem integridade. Os pacotes locais estão sem assinatura de distribuição, notarização ou publicação. Studio, Android, Web e execução distribuída permanecem propostas futuras.

## Conferir e repetir

Na raiz do repositório, use `cargo xtask ronin status --json` e consulte o [histórico do Forge](../../docs/progress.md) e o [histórico da Engine](progress.md). Os logs dos checkpoints incluem a matriz de compilação e testes. A [prova do contrato](forge-contract.md) identifica a revisão do Forge e o consumidor independente. A [integração na Unity](../../docs/integration.md) foi executada em M12, com seis testes em cada modo e uma [captura Metal](../../.ronin/evidence/M12/unity/capture.png).

Para validar os arquivos desta entrega, use os comandos abaixo a partir de `engine/`. O supervisor Python precisa de Node e de `b3sum` no PATH. Ele compara os arquivos com os hashes arquivados antes da extração e grava relatórios na saída padrão.

```sh
(cd ../dist && b3sum --check *.tar.gz.blake3)
(cd dist && b3sum --check *.tar.gz.blake3)
python3 -B ci/candidate.py
```

Para testar os fontes, instale as [dependências do checkout](../README.md). Use uma pasta nova para cada reconstrução. Os tarballs podem ter datas de criação diferentes em outra montagem. Compare também o conteúdo dos manifestos, os testes e as revisões.

```sh
sh ci/cpu.sh
cargo test --workspace --locked --no-default-features
cargo test --workspace --locked --offline -- --ignored --test-threads=1
export RONIN_AGENT_GPU=1 RONIN_REPLAY_GPU=1 RONIN_OBSERVE_GPU=1
for check in test-script test-spatial test-authoring test-journey test-creation test-animation test-reconcile test-resume test-replay test-jobs test-agent test-render test-docs package-smoke
do
    cargo xtask "$check" || exit 1
done
cargo tree --locked -p ronin-player -e normal --no-default-features --features desktop,script
RONIN_DIST=target/nova-entrega cargo xtask package
```

A partir de `engine/`, os perfis do candidato podem ser repetidos com uma cópia do Santuário. Mantenha a alimentação externa e a janela visível.

```sh
tool="$PWD/dist/RoninSDK/bin/ronin"
work=$(mktemp -d)
"$tool" example copy shrine --out "$work/courtyard"
"$tool" --root "$work/courtyard" test --suite regression --seeds 100 --headless --json --out "$work/regression"
"$tool" --root "$work/courtyard" profile --scenario complete_run --mode headless --json --out "$work/cpu.json"
"$tool" --root "$work/courtyard" profile --scenario complete_run --mode desktop --no-readback --json --out "$work/desktop.json"
```
