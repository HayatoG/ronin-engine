# Ronin Engine 2.0 · Plano de desenvolvimento

[Board privado](https://github.com/users/HayatoG/projects/3/views/1) · [Plano completo](https://github.com/users/HayatoG/projects/3/views/2) · [Prontas para iniciar](https://github.com/users/HayatoG/projects/3/views/3) · [Prioridade crítica](https://github.com/users/HayatoG/projects/3/views/4)

O objetivo é permitir que uma pessoa descreva um jogo, acompanhe a produção por agentes e receba uma build jogável, os fontes e os assets editáveis. Os mesmos contratos atendem à criação manual, ao futuro Ronin Studio e à automação.

## Revisão de E18 a E25

O [PR #63](https://github.com/HayatoG/ronin-engine/pull/63) reúne a primeira etapa da versão 2.0. Consulte os [resultados headless e os comandos para repetir](../../engine/docs/ronin-2-headless.md). As oito issues continuam abertas durante a revisão. O quadro e os checklists das issues registram o andamento.

## Estado inicial e próximas ações

A [revisão 3933617](https://github.com/HayatoG/ronin-engine/commit/39336174582ca49827930a2bd8f53a2edd7af099) encerrou o [plano anterior](../../RONIN_FORGE_ENGINE.md). O [Forge 1.0.0](../release.md) completou M00–M13 e a [transferência F1–F6](../../.ronin/evidence/forge-handoff.json). A [Engine 1.0.0-rc.1](../../engine/docs/release.md) chegou a E17 com dois jogos e um SDK testados em macOS arm64. Foram 230 testes por configuração do workspace, 12 testes nativos e 300 casos de regressão. Essas evidências são históricas. Consulte a [rotina de verificação](../ronin-run.md) e execute `cargo xtask ronin status --json` na raiz para ler o último checkpoint.

Em 28 de dezembro de 2026, as **62 tarefas da versão 2.0** estavam abertas. Há 105 relações diretas de dependência entre elas. O estado atual fica no [board privado](https://github.com/users/HayatoG/projects/3/views/1). Cada cartão leva à sua especificação Markdown e ao plano, e o índice ao fim desta página permite o caminho inverso.

1. Começar por [E18 · #1](https://github.com/HayatoG/ronin-engine/issues/1) para levantar as regras do Santuário e congelar o percurso de referência. [F14 · #26](https://github.com/HayatoG/ronin-engine/issues/26) permite trabalhar em paralelo na biblioteca do Forge.
2. Ao concluir E18, iniciar [E19 · #4](https://github.com/HayatoG/ronin-engine/issues/4) e [E22 · #6](https://github.com/HayatoG/ronin-engine/issues/6). A CI atual na raiz cobre o Forge. A Engine tem um workspace separado em `engine/`.
3. Consolidar o SDK, as cenas e os componentes. Usar [E28](E28.md) para decidir o que otimizar. As referências técnicas de cada especificação indicam pontos de partida no código existente.
4. Desenvolver o Studio e a criação por agentes em paralelo conforme as dependências. Validar o ciclo em um RPG de cinco NPCs antes de produzir a campanha maior.
5. Validar a distribuição nos três desktops e consolidar evidências para [E50](E50.md). A cooperação [E47](E47.md) é um protótipo separado. Manter a decisão de publicar independente da montagem da candidata.

## Como atualizar o progresso

Use o campo **Ordem** para consultar a sequência do plano e **Frente** para separar as dez áreas de trabalho. Os bloqueios nativos identificam as entregas anteriores a cada issue. Prioridade indica impacto e não substitui dependência.

| Estado | Quando usar |
|---|---|
| Aguardando | Algum pré-requisito permanece aberto. Registrar na issue qualquer outro impedimento. |
| Pronta | Todos os pré-requisitos foram aceitos. Conferir os cartões dependentes ao fechar ou reabrir uma tarefa. |
| Em andamento | Registrar responsável, escopo, revisão de partida e próxima ação. |
| Em revisão | Anexar PR ou commit, resultados reproduzíveis e pendências. Conferir os critérios do cartão. |
| Concluída | Confirmar as evidências, fechar a issue e revisar quais tarefas ficaram livres. |

Os checklists da issue registram o andamento real. Os arquivos Markdown preservam a definição do trabalho. Para alterar o escopo, atualizar ambos e conferir os vínculos de dependência. As propostas de teste orientam a implementação. Registrar desvios e medições inconclusivas sem convertê-los em aprovação.

## Metas de engenharia

Os números de partida vêm dos [benchmarks de E15](../../engine/docs/performance-results.md) e do [relatório de E17](../../engine/docs/release.md). A maior espera observada no M4 foi a aquisição da superfície. Separar esse tempo da simulação e da GPU antes de diminuir a qualidade gráfica.

| Indicador | Referência | Meta proposta | Como verificar |
|---|---:|---:|---|
| Intervalo entre quadros no M4, p95 | 17,55 ms | ≤ 16,67 ms | [Metal sem leitura de timestamps](../../.ronin/evidence/E17/desktop.json), 30 s de aquecimento e três janelas de 60 s |
| Simulação sem imagem | 11.447 ticks/s | ≥ 20.000 ticks/s | [Pátio](../../.ronin/evidence/E17/headless.json), uma jornada de aquecimento e 20 repetições |
| Resolução gráfica | 1280 × 720 | 1920 × 1080 | Registrar resolução interna e de saída, perfil e qualidade |
| Estresse de instâncias | 256 baús | 10.000 baús | Medir memória, chamadas de desenho, triângulos e picos de tempo |
| Desktops verificados para a Engine | macOS arm64 | macOS, Linux e Windows | Executar o jogo, restaurar save e testar atualização em cada sistema |

Registrar revisão, equipamento, sistema, cenário, seed, perfil, apresentação e consumo de memória. Comparar os mesmos percursos com e sem instrumentação. Conservar os resultados de cada perfil Low, Medium, High, Ultra e Cinematic. Acompanhar também as [limitações atuais](../../engine/docs/limitations.md).

## Do pedido à build

O Cairina coordena os modelos e os trabalhos independentes. O Game Director converte o pedido em requisitos. O World Builder monta o mapa, o Asset Artist usa o Forge e o Gameplay Engineer implementa as regras. Animation Artist, Lighting Artist e Sound Designer usam uma sequência de eventos comum. O QA Player joga e produz replays. O Performance Engineer mede e testa hipóteses. O Reviewer confere os critérios em outra cópia. Preservar as decisões entre sessões e limitar tentativas de correção.

| Ensaio | Resultado esperado |
|---|---|
| [Editor](S07.md) | Selecionar uma casa, pedir um segundo andar e conferir estilo, entrada, colisões e arquivos antes de aplicar. Desfazer a edição e [provar a travessia de uma ponte](S10.md). |
| [RPG de cinco NPCs](A01.md) | Gerar vila, comércio, missões, combate e chefe com interfaces públicas. [Corrigir uma falha reproduzível](A10.md) e entregar os fontes e a build. |
| [Ronin — Shadows of the Valley](E48.md) | Criar em terceira pessoa uma vila japonesa com interiores, floresta, rios e montanhas. Dez NPCs, espada, perseguição, ciclo de dia e noite, inventário, equipamento, cinco missões, save e chefe final em cerca de 30 minutos de jogo. |
| [Candidata](E49.md) | Conferir a campanha e os perfis, repetir a instalação externa, revisar [licenças e avisos](../../LICENSE-STATUS.md) e registrar a decisão com evidências. |

## Índice das tarefas

### 01 · Núcleo e CI

Separar os jogos da infraestrutura comum.

| Especificação | Issue | Entrega | Prioridade | Depende de |
|---|---|---|---|---|
| [E18](E18.md) | [#1](https://github.com/HayatoG/ronin-engine/issues/1) | Mapear dependências do Santuário | P0 · Crítica | Pode começar |
| [E19](E19.md) | [#4](https://github.com/HayatoG/ronin-engine/issues/4) | Extrair as regras do Santuário | P0 · Crítica | [E18](E18.md) |
| [E20](E20.md) | [#2](https://github.com/HayatoG/ronin-engine/issues/2) | Separar HUD e regras de jogo | P0 · Crítica | [E19](E19.md) |
| [E21](E21.md) | [#3](https://github.com/HayatoG/ronin-engine/issues/3) | Definir contratos entre núcleo e jogos | P0 · Crítica | [E19](E19.md), [E20](E20.md) |
| [E22](E22.md) | [#6](https://github.com/HayatoG/ronin-engine/issues/6) | Automatizar a CI no GitHub | P0 · Crítica | [E18](E18.md) |

### 02 · SDK e gameplay

Entregar contratos de script, cenas e sistemas de jogo.

| Especificação | Issue | Entrega | Prioridade | Depende de |
|---|---|---|---|---|
| [E23](E23.md) | [#7](https://github.com/HayatoG/ronin-engine/issues/7) | Publicar o contrato do SDK TypeScript 2.0 | P0 · Crítica | [E21](E21.md), [E22](E22.md) |
| [E24](E24.md) | [#5](https://github.com/HayatoG/ronin-engine/issues/5) | Implementar cenas e transições | P0 · Crítica | [E23](E23.md) |
| [E25](E25.md) | [#8](https://github.com/HayatoG/ronin-engine/issues/8) | Integrar componentes, eventos e estados | P1 · Alta | [E23](E23.md) |
| [E26](E26.md) | [#9](https://github.com/HayatoG/ronin-engine/issues/9) | Criar atributos, inventário e crafting | P1 · Alta | [E25](E25.md) |
| [E27](E27.md) | [#10](https://github.com/HayatoG/ronin-engine/issues/10) | Conectar missões, diálogos e combate | P1 · Alta | [E24](E24.md), [E26](E26.md) |

### 03 · Renderização

Medir o custo de cada recurso e oferecer perfis gráficos.

| Especificação | Issue | Entrega | Prioridade | Depende de |
|---|---|---|---|---|
| [E28](E28.md) | [#11](https://github.com/HayatoG/ronin-engine/issues/11) | Medir apresentação e simulação no M4 | P1 · Alta | [E22](E22.md) |
| [E29](E29.md) | [#12](https://github.com/HayatoG/ronin-engine/issues/12) | Implementar iluminação PBR e sombras | P1 · Alta | [E28](E28.md) |
| [E30](E30.md) | [#13](https://github.com/HayatoG/ronin-engine/issues/13) | Renderizar água e efeitos atmosféricos | P1 · Alta | [E29](E29.md) |
| [E31](E31.md) | [#14](https://github.com/HayatoG/ronin-engine/issues/14) | Simular clima e passagem do tempo | P1 · Alta | [E29](E29.md) |
| [E32](E32.md) | [#16](https://github.com/HayatoG/ronin-engine/issues/16) | Escalonar renderização por perfil gráfico | P1 · Alta | [E28](E28.md), [E30](E30.md), [E31](E31.md) |

### 04 · Animação e NPCs

Integrar movimento, colisões, navegação e decisões.

| Especificação | Issue | Entrega | Prioridade | Depende de |
|---|---|---|---|---|
| [E33](E33.md) | [#15](https://github.com/HayatoG/ronin-engine/issues/15) | Migrar skinning para GPU | P1 · Alta | [E28](E28.md) |
| [E34](E34.md) | [#17](https://github.com/HayatoG/ronin-engine/issues/17) | Integrar grafos de animação e root motion | P1 · Alta | [E33](E33.md), [E25](E25.md) |
| [E35](E35.md) | [#18](https://github.com/HayatoG/ronin-engine/issues/18) | Combinar animação, física e expressão facial | P1 · Alta | [E34](E34.md) |
| [E36](E36.md) | [#19](https://github.com/HayatoG/ronin-engine/issues/19) | Construir NavMesh e busca de caminhos | P1 · Alta | [E24](E24.md), [E25](E25.md) |
| [E37](E37.md) | [#20](https://github.com/HayatoG/ronin-engine/issues/20) | Dar percepção e rotinas aos NPCs | P1 · Alta | [E36](E36.md), [E27](E27.md), [E34](E34.md) |

### 05 · Mundo

Gerar e carregar regiões de forma reproduzível.

| Especificação | Issue | Entrega | Prioridade | Depende de |
|---|---|---|---|---|
| [E38](E38.md) | [#21](https://github.com/HayatoG/ronin-engine/issues/21) | Editar terreno e atualizar colisões | P1 · Alta | [E25](E25.md), [E36](E36.md) |
| [E39](E39.md) | [#22](https://github.com/HayatoG/ronin-engine/issues/22) | Gerar biomas por seed | P1 · Alta | [E38](E38.md) |
| [E40](E40.md) | [#25](https://github.com/HayatoG/ronin-engine/issues/25) | Particionar o mundo em chunks | P1 · Alta | [E39](E39.md) |
| [E41](E41.md) | [#23](https://github.com/HayatoG/ronin-engine/issues/23) | Carregar regiões de forma assíncrona | P1 · Alta | [E40](E40.md), [E32](E32.md) |
| [E42](E42.md) | [#24](https://github.com/HayatoG/ronin-engine/issues/24) | Persistir mudanças no mundo | P1 · Alta | [E41](E41.md), [E27](E27.md) |

### 06 · Forge 2.0

Modelar, preparar e comparar recursos 3D.

| Especificação | Issue | Entrega | Prioridade | Depende de |
|---|---|---|---|---|
| [F14](F14.md) | [#26](https://github.com/HayatoG/ronin-engine/issues/26) | Versionar receitas e componentes do Forge | P1 · Alta | Pode começar |
| [F15](F15.md) | [#28](https://github.com/HayatoG/ronin-engine/issues/28) | Editar malhas e operar sólidos | P1 · Alta | [F14](F14.md) |
| [F16](F16.md) | [#27](https://github.com/HayatoG/ronin-engine/issues/27) | Automatizar UV e pintar materiais | P1 · Alta | [F15](F15.md) |
| [F17](F17.md) | [#29](https://github.com/HayatoG/ronin-engine/issues/29) | Automatizar retopologia e assistir rigging | P1 · Alta | [F15](F15.md) |
| [F18](F18.md) | [#31](https://github.com/HayatoG/ronin-engine/issues/31) | Gerar colisores e níveis de detalhe | P1 · Alta | [F15](F15.md) |
| [F19](F19.md) | [#30](https://github.com/HayatoG/ronin-engine/issues/30) | Gerar famílias de construções e vegetação | P1 · Alta | [F14](F14.md), [F16](F16.md), [F18](F18.md) |
| [F20](F20.md) | [#32](https://github.com/HayatoG/ronin-engine/issues/32) | Comparar revisões visuais do Forge | P1 · Alta | [F17](F17.md), [F19](F19.md) |

### 07 · Studio

Editar e testar a cena com propostas reversíveis.

| Especificação | Issue | Entrega | Prioridade | Depende de |
|---|---|---|---|---|
| [S00](S00.md) | [#33](https://github.com/HayatoG/ronin-engine/issues/33) | Montar o editor nativo Ronin Studio | P1 · Alta | [E23](E23.md), [E24](E24.md) |
| [S01](S01.md) | [#34](https://github.com/HayatoG/ronin-engine/issues/34) | Sincronizar hierarquia e viewport 3D | P1 · Alta | [S00](S00.md) |
| [S02](S02.md) | [#35](https://github.com/HayatoG/ronin-engine/issues/35) | Editar propriedades pelo Inspector | P1 · Alta | [S01](S01.md), [E25](E25.md) |
| [S03](S03.md) | [#36](https://github.com/HayatoG/ronin-engine/issues/36) | Integrar catálogo de assets e Forge | P1 · Alta | [S00](S00.md), [F14](F14.md) |
| [S04](S04.md) | [#37](https://github.com/HayatoG/ronin-engine/issues/37) | Isolar execução do jogo e console | P1 · Alta | [S02](S02.md) |
| [S05](S05.md) | [#38](https://github.com/HayatoG/ronin-engine/issues/38) | Editar timeline e câmeras cinematográficas | P1 · Alta | [S04](S04.md), [E34](E34.md) |
| [S06](S06.md) | [#39](https://github.com/HayatoG/ronin-engine/issues/39) | Mostrar métricas no Profiler | P1 · Alta | [S04](S04.md), [E28](E28.md) |
| [S07](S07.md) | [#40](https://github.com/HayatoG/ronin-engine/issues/40) | Enviar contexto da seleção aos agentes | P1 · Alta | [S02](S02.md), [S03](S03.md), [A00](A00.md) |
| [S08](S08.md) | [#42](https://github.com/HayatoG/ronin-engine/issues/42) | Pré-visualizar propostas de edição | P1 · Alta | [S07](S07.md), [F20](F20.md) |
| [S09](S09.md) | [#41](https://github.com/HayatoG/ronin-engine/issues/41) | Aplicar e desfazer mudanças de agentes | P1 · Alta | [S08](S08.md) |
| [S10](S10.md) | [#43](https://github.com/HayatoG/ronin-engine/issues/43) | Validar a criação de uma ponte pelo Studio | P1 · Alta | [S09](S09.md), [S05](S05.md), [S06](S06.md), [E36](E36.md) |

### 08 · Agentes

Transformar um pedido em uma build revisada e reproduzível.

| Especificação | Issue | Entrega | Prioridade | Depende de |
|---|---|---|---|---|
| [A00](A00.md) | [#45](https://github.com/HayatoG/ronin-engine/issues/45) | Definir orquestração multimodelo no Cairina | P1 · Alta | [E23](E23.md) |
| [A01](A01.md) | [#44](https://github.com/HayatoG/ronin-engine/issues/44) | Planejar jogos com o Game Director | P1 · Alta | [A00](A00.md) |
| [A02](A02.md) | [#46](https://github.com/HayatoG/ronin-engine/issues/46) | Construir mapas com o World Builder | P1 · Alta | [A01](A01.md), [E39](E39.md), [E36](E36.md) |
| [A03](A03.md) | [#48](https://github.com/HayatoG/ronin-engine/issues/48) | Produzir assets com o Asset Artist | P1 · Alta | [A01](A01.md), [F20](F20.md) |
| [A04](A04.md) | [#47](https://github.com/HayatoG/ronin-engine/issues/47) | Implementar mecânicas com o Gameplay Engineer | P1 · Alta | [A01](A01.md), [E27](E27.md) |
| [A05](A05.md) | [#49](https://github.com/HayatoG/ronin-engine/issues/49) | Coordenar animação, luz e áudio | P1 · Alta | [A02](A02.md), [A03](A03.md), [E35](E35.md), [E31](E31.md) |
| [A06](A06.md) | [#50](https://github.com/HayatoG/ronin-engine/issues/50) | Automatizar partidas com o QA Player | P1 · Alta | [A04](A04.md), [A05](A05.md) |
| [A07](A07.md) | [#52](https://github.com/HayatoG/ronin-engine/issues/52) | Diagnosticar gargalos com o Performance Engineer | P1 · Alta | [A06](A06.md), [E32](E32.md) |
| [A08](A08.md) | [#51](https://github.com/HayatoG/ronin-engine/issues/51) | Persistir decisões e aprender com falhas | P1 · Alta | [A06](A06.md) |
| [A09](A09.md) | [#53](https://github.com/HayatoG/ronin-engine/issues/53) | Revisar mudanças com um agente independente | P1 · Alta | [A07](A07.md), [A08](A08.md), [F20](F20.md) |
| [A10](A10.md) | [#54](https://github.com/HayatoG/ronin-engine/issues/54) | Fechar o ciclo de autocorreção e build | P1 · Alta | [A09](A09.md) |

### 09 · Plataformas e rede

Validar três desktops e testar cooperação em separado.

| Especificação | Issue | Entrega | Prioridade | Depende de |
|---|---|---|---|---|
| [E43](E43.md) | [#55](https://github.com/HayatoG/ronin-engine/issues/55) | Validar a Engine no Windows | P2 · Média | [E22](E22.md), [E32](E32.md) |
| [E44](E44.md) | [#57](https://github.com/HayatoG/ronin-engine/issues/57) | Validar a Engine no Linux | P2 · Média | [E22](E22.md), [E32](E32.md) |
| [E45](E45.md) | [#56](https://github.com/HayatoG/ronin-engine/issues/56) | Empacotar para três desktops | P2 · Média | [E43](E43.md), [E44](E44.md) |
| [E46](E46.md) | [#58](https://github.com/HayatoG/ronin-engine/issues/58) | Criar ferramentas de diagnóstico de distribuição | P2 · Média | [E45](E45.md) |
| [E47](E47.md) | [#59](https://github.com/HayatoG/ronin-engine/issues/59) | Prototipar multiplayer cooperativo | P2 · Média | [E25](E25.md), [E42](E42.md) |

### 10 · Campanha e entrega

Validar Shadows of the Valley e a candidata 2.0.

| Especificação | Issue | Entrega | Prioridade | Depende de |
|---|---|---|---|---|
| [E48](E48.md) | [#61](https://github.com/HayatoG/ronin-engine/issues/61) | Construir Shadows of the Valley | P1 · Alta | [A10](A10.md), [E42](E42.md), [E37](E37.md), [S10](S10.md) |
| [E49](E49.md) | [#60](https://github.com/HayatoG/ronin-engine/issues/60) | Validar o jogo e as metas da Engine 2.0 | P1 · Alta | [E48](E48.md), [E46](E46.md) |
| [E50](E50.md) | [#62](https://github.com/HayatoG/ronin-engine/issues/62) | Preparar a candidata Ronin Engine 2.0 | P1 · Alta | [E49](E49.md) |
