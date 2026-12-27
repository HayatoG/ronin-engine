# Ronin Forge

## M00 — 27/12/2026

- Estado — iniciado. A pasta estava vazia, sem Git, Cargo, xtask ou instruções locais.
- Ambiente — macOS arm64, Rust e Cargo 1.98.1 stable, Node 26.15.1, npm 11.21.3. Sem editor Unity encontrado em /Applications/Unity/Hub/Editor.
- Planos movidos da pasta Downloads, SHA-256 iguais antes e depois. Roteiro unificado d783b3562d5f50f67acdf0db1f0bd1b07801a588d0f731cc5fcaabae255365dc e roteiro da Engine 1c72c1e58e71d0b3abc40e542b0f08bd75545de43cf8d2d5db0b17a3d2d264dc.
- Decisão — Git local, Forge na raiz, consumidor e futura Engine independentes. Ver [continuidade](ronin-run.md). Sem publicação.
- Próxima ação — validar o controlador, o experimento GLB e o build CPU.

## M00 · Resultado comprovado

A verificação CPU passou nas duas configurações e em cópia limpa offline. Os testes confirmaram perda de metadados na conversão tipada, recuperação do cursor, exclusão de gravações concorrentes e rejeição de transferência incompleta ou vencida. Ver ADRs 0001–0003 e .ronin/evidence/M00/dependencies.json. Unity permanece pendente.

[Comandos e relatório](../.ronin/evidence/M00/run-9LvyjM/summary.json). Próxima ação — Gerar e validar o herói animado e implementar inspect.

## M01 · Resultado comprovado

Gerador sintético, validação limitada, inspeção por ID e filtros. Khronos aceitou quatro GLBs sem erros ou avisos e detectou BUFFER_VIEW_TOO_LONG no negativo. [Resultados](../.ronin/evidence/M01/validator.json) e [inspeção](../.ronin/evidence/M01/hero.json). Em cópia limpa faltava o módulo do validador, restaurado com npm ci offline. O cache compartilhado guardou a raiz da cópia, corrigida para o diretório de execução. Testes repetidos na raiz com recompilação dos pacotes locais.

[Comandos e relatório](../.ronin/evidence/M01/run-4KlpYk/summary.json). Próxima ação — Importar por hash, mover o projeto e exportar bytes exatos.

## M02 · Resultado comprovado

O teste T01, a alteração de pasta com caracteres Unicode, o conflito de publicação, a origem adulterada, a migração v0 e a recusa de versão futura passaram. O exemplo Bash confirmou igualdade byte a byte. O script PowerShell aguarda execução. O armazenamento local rejeita links simbólicos e ainda exige controle adicional contra troca hostil de diretório entre chamadas.

[Comandos e relatório](../.ronin/evidence/M02/run-J2RYAC/summary.json). Próxima ação — Planejar e aplicar node.scale_local com revisão e histórico.

## M03 · Resultado comprovado

A escala alterou somente o token selecionado. Testes T04–T06, histórico, descarte de redo, interrupção após checkpoint e concorrência entre processos passaram. Exemplo Bash executado. Limites atuais de 256 operações no documento, 32 desfazimentos e 256 MiB de checkpoints. A aprovação estrita depende do M04.

[Comandos e relatório](../.ronin/evidence/M03/run-uu6dRK/summary.json). Próxima ação — Comparar preservação e poses e validar a demonstração do capacete.

## M04 · Resultado comprovado

[Demonstração do capacete](../.ronin/evidence/M04/helmet/verify.json) e [controles negativos](../.ronin/evidence/M04/helmet/negative.json). Somente /nodes/3/scale mudou. 48 comparações de vértices em três poses. BIN idêntico, zero erros e avisos Khronos antes e depois. T02, T03 e T07 passaram. O avaliador inicial cobre LINEAR com um conjunto de pesos.

[Comandos e relatório](../.ronin/evidence/M04/run-r4UyU0/summary.json). Próxima ação — Construir baú e kit de porta por receita incremental e geometria validada.

## M05 · Resultado comprovado

T09, igualdade incremental e completa, reaproveitamento de malha, mudanças de pivô sem reempacotamento, perfis côncavos e limites de topologia passaram. [Khronos](../.ronin/evidence/M05/validation.json) aprovou os três modelos procedurais. Tangentes e UV ainda sem textura geram informações. Interseções entre faces 3D distintas ainda não são diagnosticadas em geral.

[Comandos e relatório](../.ronin/evidence/M05/run-tmNfzl/summary.json). Próxima ação — Selecionar e editar regiões de malha sem destruir costuras.

## M06 · Resultado comprovado

T08, mapas topológicos, edição de instância, costuras e erros sem publicação passaram. [Seleção da placa](../.ronin/evidence/M06/top.json), [validação](../.ronin/evidence/M06/plate.json). O teste inicial de corte perdeu o vínculo da tampa, corrigido no mapeamento. Booleanas experimentais testadas com caixas, inclusive volume e faces coplanares.

[Comandos e relatório](../.ronin/evidence/M06/run-JsbzH7/summary.json). Próxima ação — Renderizar o baú e as três poses com materiais e UVs.

## M07 · Resultado comprovado

T10 e matrizes CPU e Metal no Apple M4 passaram, incluindo oclusão, material, mapas e poses. Conferidas a [folha do baú](../.ronin/evidence/M07/cpu/sheet.png), [ampliação](../.ronin/evidence/M07/helmet-detail.png) e [captura Metal](../.ronin/evidence/M07/metal/iso.png). Limites de texturas e transparência em docs/preview.md.

[Comandos e relatório](../.ronin/evidence/M07/run-mv3BHf/summary.json). Próxima ação — Executar o fluxo do baú por MCP e CLI.

## M08 · Resultado comprovado

T11 e sessão MCP por stdio passaram. Nove chamadas de ferramenta reproduziram o lote e a revisão da CLI, com GLB idêntico. [Métricas](../.ronin/evidence/M08/metrics.json), [diff](../.ronin/evidence/M08/diff.json) e [imagens](../.ronin/evidence/M08/sheet.png). O pico de RSS é amostrado. Publicação em diretório único, cancelamento cooperativo e recusa de links testados. Ver docs/agents.md.

[Comandos e relatório](../.ronin/evidence/M08/run-xNZ12H/summary.json). Próxima ação — Validar clips interpolados, rigging, morphs e abertura do baú.

## M09 · Resultado comprovado

O avaliador independente e o contrato nativo passaram nas provas de pose e no T12. A tampa atinge 100° sem deriva do pivô, a mão move o acessório na variante do herói e o lote inválido não substitui o clipe. [Fechado](../.ronin/evidence/M09/chest-0.png), [metade](../.ronin/evidence/M09/chest-0.5.png) e [aberto](../.ronin/evidence/M09/chest-1.png). A edição de referência preserva 60 posições em quatro poses. A projeção baricêntrica continua experimental após erro de 0,27951 m no caso sintético junto à articulação. [Perfil e restrições](character.md).

[Comandos e relatório](../.ronin/evidence/M09/run-VZveEp/summary.json). Próxima ação — Preparar perfis de bake, LOD e colisores.

## M10 · Resultado comprovado

[Bake](bake.md) entrega GLB, manifesto verificado, relatório e bundle portátil. A cena do baú usa 29 instâncias e 15 malhas. [Resultados e checksums](../examples/game/checksums.json). T13 reduziu o cubo de 24 para 12 triângulos e reteve 14 com aresta protegida. O painel reduzido foi relido com apenas uma malha visível. Nos quatro modelos de referência prevaleceu a proteção da base. T14 mediu 2,30 m de vão vertical, permitiu 0,90 m e bloqueou 0,65 m com requisito de 0,74 m. As estimativas, as limitações de simplificação e a colisão em repouso estão documentadas. O leitor de distribuição tem perfil restrito a GLB autocontido de cena única com TRS e recursos nomeados.

[Comandos e relatório](../.ronin/evidence/M10/run-8D7DUn/summary.json). Próxima ação — Testar glTF local, robustez, migrações e benchmarks de assets.

## M11 · Resultado comprovado

A suíte completa e o validador passaram. A [matriz de formatos](format-matrix.md) registra 23 extensões e limites da cópia opaca. T15 inclui migração, rejeição de versão futura, truncamentos, 512 rodadas determinísticas, interrupção de processo e concorrência. O glTF local foi testado no macOS e exporta uma representação GLB autocontida. OBJ estático é apenas saída. [Duas séries em release](bench-results.md) incluem 43 operações cada. O preview de 1 milhão de triângulos passou de 677,6 MiB para 208,0 MiB de RSS. A verificação ampliada encontrou o Editor Unity 6000.7.1f1 no volume externo, fora do diretório padrão antes consultado. A indicação inicial de editor ausente fica corrigida. O resultado da integração será verificado em M12.

[Comandos e relatório](../.ronin/evidence/M11/run-qJyen4/summary.json). Próxima ação — Validar consumidor Rust externo e preparar ensaio Unity isolado.

## M12 · Resultado comprovado

O [consumidor independente](integration.md) passou em 5 testes runtime e 4 authoring. Os snapshots dos quatro modelos tiveram 1.711.348 bytes por modo e [diferença máxima zero](../.ronin/evidence/M12/parity.json). T16 rejeitou revisão trocada mantendo o modelo anterior. T17 conferiu cinco poses e a orientação de 600 triângulos. O Editor 6000.7.1f1 em SSD externo executou glTFast 6.21.0 em projeto isolado. Após corrigir o oráculo da amplitude do morph e da posição de referência do corpo, houve 6/6 em [EditMode](../.ronin/evidence/M12/unity/headless.json) e 6/6 com [Metal M4](../.ronin/evidence/M12/unity/summary.json). [Captura do baú](../.ronin/evidence/M12/unity/capture.png). O adaptador corrige sinais das tangentes dessa versão e cobre os colisores de caixa e LODs protegidos do corpus. A validação nativa de Linux e Windows permanece externa.

[Comandos e relatório](../.ronin/evidence/M12/run-0M8BkQ/summary.json). Próxima ação — Empacotar Forge local, provar instalação offline e executar a transferência F1–F6.

## M13 · Resultado comprovado

Forge local 1.0.0 aprovado na [lista de liberação](release.md). [T18](../.ronin/evidence/M13/package.json) publicou o pacote macOS arm64 com 70 arquivos. [Teste com rede e repositório bloqueados](../.ronin/evidence/M13/offline.log) passou e b3sum confirmou [arquivo e conteúdo](../.ronin/evidence/M13/checksums.log). O [consumidor 1.0](../.ronin/evidence/M13/consumer/parity.json) reproduziu os dados sem divergência. Avisos locais cobrem a build CPU, com 13 textos pendentes apenas em dependências de outras plataformas ou opcionais. A distribuição permanece sem publicação, assinatura de distribuição ou notarização. [Contrato de transferência](engine-handoff.md).

[Comandos e relatório](../.ronin/evidence/M13/run-HhTn9t/summary.json). Próxima ação — Conferir F1–F6 em compilação limpa e avançar diretamente para E00.

## Transferência F1–F6 e encerramento da Engine

A [transferência](../.ronin/evidence/forge-handoff.json) foi aprovada sobre o Forge 1.0.0 da revisão `7e8f58ca0a40de6aef995b253942dc43f41283d7`. O hash das entradas do Forge permaneceu `6f179a6208b21bb03ea44cdd05f866675f0ac85e176fe95e99b7ae1ba84fbf5e` ao longo da Engine. E00 começou na mesma execução. Em E17, os [testes do cursor](../.ronin/evidence/E17/continuity.log) recusaram provas antigas, incompletas ou adulteradas. A [ponte de autoria e leitura em disco](../.ronin/evidence/E17/forge.json) e o [consumidor independente](../.ronin/evidence/E17/consumer/parity.json) voltaram a conferir baú, portas e herói. O validador externo confirmou as [12 expectativas](../.ronin/evidence/E17/validator.json), incluindo as rejeições deliberadas.

O [cursor](../.ronin/run.json) chegou a E17 com status `completed`. Os [15 comandos finais](../.ronin/evidence/E17/run-ok9ZL1/summary.json) passaram no macOS arm64. A [entrega da Engine](../engine/docs/release.md) lista as builds, hashes e limitações. O [diário da Engine](../engine/docs/progress.md) registra E00–E17. Os jogos e o SDK estão em `engine/dist/`, separados do pacote do Forge em `dist/`. A execução nativa em Linux e Windows continua sem validação. Sem publicação, serviço externo de execução ou novo projeto iniciado.
