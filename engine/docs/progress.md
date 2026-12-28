# Progresso da Ronin Engine

## Ronin 2.0 · E18–E25 em revisão

[Resultados e comandos headless](ronin-2-headless.md) · [PR #63](https://github.com/HayatoG/ronin-engine/pull/63) · [Plano](../../docs/ronin-2/README.md). A validação é independente da entrega local E17.

## Histórico da série 1.0

[F1–F6](../../.ronin/evidence/forge-handoff.json) aprovadas na revisão 7e8f58c. M12 repetido ao abrir E00. Verificação nativa em macOS arm64.

## E00 · Resultado comprovado

Contrato v1 único, fachada limitada à ponte e verificação de origem ativa. As duas rotas concordam em 12 poses de quatro assets. Cinco testes no workspace, três na compilação limpa da ponte. Consulte [comparação](../../.ronin/evidence/E00/verify-forge.json) e [decisão](adr/0001-workspace.md).

[Comandos e relatório](../../.ronin/evidence/E00/run-ql4iTo/summary.json). Próxima ação — Registrar assets por geração e trocar as duas instâncias de baú no limite do tick.

## E01 · Resultado comprovado

Dois baús compartilham a nova revisão de 1,60 m, mantendo posições e fases. A dobradiça em uso e o manifesto de outra porta foram recusados. Trinta séries de dez mil movimentos em release mantiveram buffers idênticos com zero preparo. A [prova](../../.ronin/evidence/E01/asset-diff.json) e o [consumidor mínimo](assets.md) registram a árvore sem autoria.

[Comandos e relatório](../../.ronin/evidence/E01/run-BXSrKR/summary.json). Próxima ação — Implementar ECS, simulação fixa a 60 Hz e digest com inputs reproduzíveis.

## E02 · Resultado comprovado

ECS sem GPU e agendamento a 60 Hz. As dez trajetórias de 3.600 ticks coincidiram. O desvio no tick 184 aponta para a translação X do jogador. Vinte processos com entrada neutra repetiram o mesmo digest de seu cenário. [Prova](../../.ronin/evidence/E02/headless.json), [medição](../../.ronin/evidence/E02/metrics.json) e [decisões](adr/0002-headless.md).

[Comandos e relatório](../../.ronin/evidence/E02/run-msQymh/summary.json). Próxima ação — Criar o projeto declarativo, validar prefabs e montar as três variantes do pátio.

## E03 · Resultado comprovado

Três templates gerados em diretórios novos, comandos new, check e inspect validados em processos independentes. O pátio tem oito assets e três cenas. Migração em cópia, herança, recarga, duplicação, reparentamento e undo verificados. [Mapa](../../.ronin/evidence/E03/map.json) e [schemas](../../.ronin/evidence/E03/schemas.json).

[Comandos e relatório](../../.ronin/evidence/E03/run-FTbVaF/summary.json). Próxima ação — Integrar Rapier, executar as três jornadas com inputs congelados e verificar os vãos.

## E04 · Resultado comprovado

Rapier 0.36.1, cápsula e ações reais a 60 Hz. A chave foi negada na fixture trancada, o primeiro contato da porta estreita ocorreu no tick 137 e a vitória no tick 322 tanto na larga quanto na corrigida. [Comparativo](../../.ronin/evidence/E04/journey.json) e [ensaio reproduzível](adr/0003-physics.md). A regressão de apoio no piso e os testes temporais apontados na revisão foram corrigidos.

[Comandos e relatório](../../.ronin/evidence/E04/run-y1DKQh/summary.json). Próxima ação — Extrair quadro 3D, renderizar em Metal e implementar janela e captura com IDs e profundidade.

## E05 · Resultado comprovado

Renderização wgpu 30 no Metal (Apple M4) e janela winit com 8 apresentações e resize real. O passe de IDs excluiu o alvo escondido, recuperou-o ao retirar a parede e acertou o quadrante e a profundidade na imagem assimétrica de 257 × 193. Cor e IDs iguais após recriar o dispositivo. Janela e captura usam os mesmos alvos, sem readback na apresentação. Testado erro de backend vazio. [Captura inicial](../../.ronin/evidence/E05/player.png), [relatório](../../.ronin/evidence/E05/render.json) e [formatos](render.md). Herói de calibração ainda simples e câmera ocluída ao cruzar o portal no tick 184, a integrar em E06.

[Comandos e relatório](../../.ronin/evidence/E05/run-venMdJ/summary.json). Próxima ação — Integrar animação, câmera e troca atômica da cena.

## E06 · Resultado comprovado

O novo personagem original com ciclos de repouso e caminhada foi validado no Metal. Sete poses e 176.694 posições amostradas, erro máximo de 2,39 × 10⁻⁷ m. A câmera passou pelos 360 ticks e o baú está visível ao atravessar o portão. No tick 120 os dois baús passaram de 1,20 a 1,60 m na física e na GPU conservando 60% e 0% de abertura. Quatro falhas de substituição preservaram a revisão ativa. [Prova](../../.ronin/evidence/E06/animation.json), [travessia](../../.ronin/evidence/E06/tick-184.png) e [decisões](adr/0004-animation.md).

[Comandos e relatório](../../.ronin/evidence/E06/run-lmYQpZ/summary.json). Próxima ação — Integrar HUD, saves, efeitos e distribuição local do player.

## E07 · Resultado comprovado

Player local de desenvolvimento em engine/dist/dev/Santuario. Jornada desktop no Apple M4 com 17 efeitos espaciais originais a 48 kHz, sem perda ou duplicação. Recarga silenciosa após o tick 130 atingiu o mesmo estado e digest. Menus e HUD em 1280×720, 1920×1080 e 1024×768, áreas de clique e foco testados. Controle com entradas sintéticas, sem hardware físico. Migração v0, rollback de save e selo único passaram. [Guia](desktop.md), [partida](../../.ronin/evidence/E07/full.json), [retomada](../../.ronin/evidence/E07/load.json) e [menu](../../.ronin/evidence/E07/Start-1280.png).

[Comandos e relatório](../../.ronin/evidence/E07/run-exnafL/summary.json). Próxima ação — Integrar SDK TypeScript e VM isolada e migrar a lógica do jogo.

## E08 · Resultado comprovado

SDK 1, TypeScript 5.9.3, esbuild 0.25.12 e QuickJS via rquickjs 0.15.0. Paridade de flags, inventário, posição, eventos e fases nos 840 ticks de três cenários. Compilação inválida, loop, migração, sobrecarga e recompensa recusada preservaram estado. A localização no TS foi recuperada pelo mapa de origem. Player executado com ambiente vazio. Cenário completo em sandbox macOS, com sondas de leitura e escrita recusadas. [Provas](../../.ronin/evidence/E08/scripts.json), [isolamento](../../.ronin/evidence/E08/isolation.json) e [decisões](adr/0005-scripting.md).

[Comandos e relatório](../../.ronin/evidence/E08/run-8dJCmj/summary.json). Próxima ação — Integrar autoria conjunta do Forge e da cena com histórico e recuperação atômica.

## E09 · Resultado comprovado

A transação do portão mudou a passagem física após o tick 130 e manteve a vitória na retomada. O primeiro lote de controle falhou na operação 2 por entidade ausente. A substituição correta, undo, redo e repetição idempotente passaram. A falha injetada de preparação gráfica manteve a revisão. Pedestais locais mediram 0,32 e 0,66 m. [Provas](../../.ronin/evidence/E09/authoring.json) e [desktop TypeScript](../../.ronin/evidence/E09/desktop.json). O leitor do diário recupera gravações interrompidas. Leitura direta sem o bloqueio pode observar substituições intermediárias.

[Comandos e relatório](../../.ronin/evidence/E09/run-DtbbO5/summary.json). Próxima ação — Fechar CLI, sessão IPC e MCP.

## E10 · Resultado comprovado

CLI em processos distintos e cliente MCP negociado em 2025-11-25 produziram o mesmo diff, erros, eventos, estado e pixels de captura no Metal. O primeiro cliente Unix acusou EINVAL ao reprogramar o timeout no macOS com resposta pendente. A leitura com prazo e socket sem bloqueio resolveu a falha. [Paridade, expiração, queda, cancelamento e concorrência](../../.ronin/evidence/E10/client.json). O IPC exige Unix. [Guia PT](agents.md) e [EN](agents-en.md).

[Comandos e relatório](../../.ronin/evidence/E10/run-2CX1O4/summary.json). Próxima ação — Criar e verificar o segundo jogo por agente em diretório vazio.

## E11 · Resultado comprovado

O agente criou [A Vigília das Lanternas](../examples/lanterns/game-spec.md) fora do repositório em cerca de 7,5 minutos sem intervenção humana. O primeiro lote tinha material sem uso e o agente corrigiu a receita. Enviei o complemento público da lista de sons. A repetição no desktop passou de 14 para 17 efeitos sem perdas. As 47 operações em quatro lotes reproduziram o conteúdo exato. Duas vitórias com reinício por clique simulado, teste negativo e ordem inversa verificados. [Diário](../examples/lanterns/development.md), [testes](../../.ronin/evidence/E11/creation.json), [janela](../../.ronin/evidence/E11/desktop.json) e [imagem](../../.ronin/evidence/E11/play.png). A prévia contém fontes privadas.

[Comandos e relatório](../../.ronin/evidence/E11/run-IcuzuO/summary.json). Próxima ação — Implementar replay estrito, marcadores, busca e divergências.

## E12 · Resultado comprovado

A primeira divergência no tick 182 após recarregar o contato do tick 175 foi corrigida com ordem estável de criação de colisores. A tentativa por nome de peça perdeu o contato com a folha fechada. Agora todos os testes passaram. Verificamos 755 e 847 ticks após a retomada com troca de cena, contatos, timers e animação. A ramificação e a redução localizaram o primeiro campo divergente no tick 184. A imagem do replay coincidiu com a de cenário. Busca desde a origem, sem checkpoint acelerado geral. [Provas](../../.ronin/evidence/E12/replay.json), [ADR](adr/0006-replay.md) e [reprodução](replay.md).

[Comandos e relatório](../../.ronin/evidence/E12/run-XBOOiz/summary.json). Próxima ação — Medir visibilidade, oclusão e observação espacial com e sem GPU.

## E13 · Resultado comprovado

O Santuário mostrou 6.470 pixels do baú. Ao deslocar a parede, 27 de 27 raios atingiram wall_left e o mapa de IDs ficou com zero pixels do baú. Restaurar a parede recuperou todos os pixels, com erro máximo de canal zero. Fora de câmera e além de 100 m deram diagnósticos distintos. Os dez comandos do [guia](observation.md) passaram em diretório novo. CLI e MCP mediram a região e o cursor. Calibração disponível em Metal Apple M4. [Dados de oclusão](../../.ronin/evidence/E13/observe.json), [folha](../../.ronin/evidence/E13/sheet.png) e [calibração](../../.ronin/evidence/E13/calibration.log).

[Comandos e relatório](../../.ronin/evidence/E13/run-jPqVHx/summary.json). Próxima ação — Executar QA em lote e ciclo protegido de correção A/B/C.

## E14 · Resultado comprovado

O Codex reproduziu o bloqueio com a porta aberta, mudou apenas o vão para 0,90 m e seus derivados, confirmou o primeiro desvio de posição no tick 137 e a vitória no 322. O retorno ao baú após recarga coincidiu em 442 ticks e quatro cadências. A redução de 360 para 245 manteve a mesma asserção e os contatos. A combinação de edição de arte e interação passou, a dependência concorrente de gate_frame foi recusada. [Ciclo A/B/C e conflito](../../.ronin/evidence/E14/abc.json), [guia](qa.md) e [combinação](reconcile.md). A [primeira rodada](../../.ronin/evidence/E14/busy-qa.json) teve três prazos de VM inconclusivos. Separar tempo de CPU e prazo de parede corrigiu o efeito da concorrência. Em release, [300/300 casos nas 100 seeds](../../.ronin/evidence/E14/reference.json) e [72 mutações](../../.ronin/evidence/E14/mutation.json), 38 aprovações, 12 derrotas e 22 suspeitas reproduzidas. Corrigimos também a colisão dos nomes de diretórios dos testes do player. As duas suítes passaram.

[Comandos e relatório](../../.ronin/evidence/E14/run-mXNeER/summary.json). Próxima ação — Instrumentar o runtime, medir cenários de referência e verificar trabalhos locais isolados.

## E15 · Resultado comprovado

A referência em Metal mediu quatro cargas e uma rodada de controle. No Pátio, o p95 de 17,50 ms sem leitura da GPU ainda supera a meta de 16,67 ms. A simulação do Pátio alcançou mediana de 9.904 ticks/s em três séries de 20 jornadas com digests preservados. Os 20 deslocamentos de uma instância mantiveram geometria e texturas. O acesso ao SSD caiu durante a primeira tentativa de edição. O repositório passou no fsck e duas cargas foram executadas integralmente em cópia local. [Medições](performance-results.md), [contrato](jobs.md), [R18 e equivalência com dez asserções](../../.ronin/evidence/E15/jobs.json). Não houve serviço de execução externo.

[Comandos e relatório](../../.ronin/evidence/E15/run-PRZaAw/summary.json). Próxima ação — Gerar dois pacotes de jogo autônomos e o kit de desenvolvimento externo.

## E16 · Resultado comprovado

Os dois jogos iniciaram e venceram no Metal sem rede, checkout ou ferramentas no PATH. O teste usou dados limpos em HOME temporário na conta existente e áudio desativado. A atualização 1.0.0 → 1.0.1 reaproveitou o save do tick 130. GLB ausente e manifesto adulterado recusados. A instalação externa com Node refez os exemplos e gerou um projeto e build novos. [R19 e SDK](../../.ronin/evidence/E16/package.json), [montagem de verificação](../../.ronin/evidence/E16/archive.json), [testes do player](../../.ronin/evidence/E16/distribution.log), [manual](package.md). A primeira compilação concorrente começou antes do novo módulo e da dependência toml e foi refeita após a integração. A auditoria encontrou caminhos do host nos binários de desenvolvimento. Os executáveis de entrega, recompilados com remapeamento dos caminhos, passaram pela inspeção. Há 16 atribuições suplementares para revisão. Sem assinatura de distribuição ou publicação.

[Comandos e relatório](../../.ronin/evidence/E16/run-aAP1k4/summary.json). Próxima ação — Repetir o contrato Forge, a criação com o SDK instalado e toda a matriz do candidato local.

## E17 · Resultado comprovado

A revisão validada foi `d3c9b57348ca8a7c9213f5329c1bf20aa5ac9715`, com hash de entradas `af36dfb7b4921585608ccdc87341e0d150a08e003751210009239a376a9ee268`. Os 15 comandos finais passaram. Cada configuração do workspace executou 230 testes sem falhas. Os mesmos 12 testes que dependem de recursos do host foram [executados separadamente](../../.ronin/evidence/E17/native.log), todos aprovados. Outros sete testes da simulação passaram com os recursos padrão desativados. Conferimos [schemas](../../.ronin/evidence/E17/schemas.json), [guias](../../.ronin/evidence/E17/docs.json), [simulação](../../.ronin/evidence/E17/simulation.json), [CLI e MCP com captura](../../.ronin/evidence/E17/agent.json), [Metal](../../.ronin/evidence/E17/render.json) e [pacotes offline](../../.ronin/evidence/E17/package.json). O SDK e os dois jogos reproduziram o manifesto da entrega.

O [contrato do Forge](forge-contract.md) foi revalidado. O [desafio de criação](challenge.md) foi repetido sem intervenção humana no jogo. Os [300 casos](../../.ronin/evidence/E17/regression.json) passaram em 100 seeds, inclusive após repetir o comando de cópia. Corrigimos o orçamento de pilha da VM, a serialização de JSON e a recriação do personagem na cópia otimizada do Santuário. O ensaio gráfico interrompido pela perda do diretório no SSD externo foi reiniciado no disco interno. O [perfil final](../../.ronin/evidence/E17/desktop.json) de 10.801 quadros em 180 s confirmou p95 de 17,55 ms, acima da meta de 16,67 ms. [Relatório R01–R20](release.md), [instalação externa](../../.ronin/evidence/E17/installed.json) e [inventário da entrega](../../.ronin/evidence/E17/release.json). Candidato local macOS arm64. Linux e Windows aguardam teste nativo. A distribuição permanece sem publicação e sem assinatura de distribuição.

[Comandos e relatório](../../.ronin/evidence/E17/run-ok9ZL1/summary.json). Próxima ação — Candidato local entregue. Conservar os pacotes e as provas para futuras verificações.
