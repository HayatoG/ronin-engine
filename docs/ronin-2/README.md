# Ronin Engine 2.0 · Plano de desenvolvimento

Permitir que uma pessoa descreva um jogo, acompanhe sua criação por agentes e receba uma versão jogável, testada e otimizada. Preservar a criação manual, o código-fonte e os assets editáveis.

## Ponto de partida

O commit [3933617](https://github.com/HayatoG/ronin-engine/commit/39336174582ca49827930a2bd8f53a2edd7af099) registra o checkpoint E17. O [plano anterior](../../RONIN_FORGE_ENGINE.md) cobre até E17 e a [rotina local](../ronin-run.md) descreve como conferir evidências. O Forge fica na raiz e a Engine em `engine/`. Antes de implementar, consultar os relatórios e executar `cargo xtask ronin status --json` na raiz.

Este plano desdobra o texto fornecido em 62 tarefas propostas. A numeração dentro de cada faixa, as dependências e os testes são sugestões de execução. Acompanhar o estado atual nas issues privadas. Ao iniciar, registrar responsável e escopo. Ao concluir, vincular PR, evidências e eventuais pendências. Não marcar como concluída uma meta sem medição.

## Ordem de trabalho

1. Começar pelo levantamento E18 e a infraestrutura de CI E22. Iniciar F14 em paralelo. Extrair as regras do Santuário antes de consolidar o SDK e as cenas.
2. Usar E28 para orientar renderização, animação e mundo. Avançar Studio e Cairina conforme os contratos públicos ficarem disponíveis.
3. Testar primeiro o RPG de cinco NPCs em A01–A10. Usar o terceiro jogo, **Ronin — Shadows of the Valley**, como prova integrada de cerca de 30 minutos com dez NPCs e cinco missões. Registrar limitações das APIs durante a produção.
4. Validar os pacotes nos três desktops. E47 é uma exploração de multiplayer cooperativo independente da campanha. E50 prepara uma candidata local sem publicar a versão.

## Metas de engenharia

Os números vieram do diagnóstico anexado e precisam ser reproduzidos. O diagnóstico também aponta uma luz direcional, deformação na CPU e espera na aquisição da superfície. Verificar essas hipóteses no código e nas medições.

| Indicador | Referência do anexo | Meta proposta |
|---|---:|---:|
| Frame time p95 no M4 | 17,55 ms | ≤ 16,67 ms |
| Simulação sem renderização | 11.447 ticks/s | ≥ 20.000 ticks/s |
| Resolução gráfica validada | 720p | 1080p |
| Estresse com baús | 256 | 10.000 instâncias |
| Desktops verificados | 1 | 3 |

Registrar commit, dispositivo, sistema, cena, seed, perfil gráfico, resolução, VSync, aquecimento, duração e amostras. Separar custo da simulação, renderização e apresentação. Acompanhar qualidade visual junto com desempenho.

## Fluxo de criação assistida

O Cairina coordena modelos e especialidades. O Game Director planeja, o World Builder constrói mapas e o Asset Artist usa o Forge. O Gameplay Engineer implementa mecânicas. Animation Artist, Lighting Artist e Sound Designer trabalham na apresentação. QA Player e Performance Engineer produzem evidências para correções. O Reviewer avalia de forma independente. As decisões persistem entre sessões e cada correção exige novo teste.

No Studio, selecionar uma casa, solicitar um segundo andar, revisar aparência, entrada, colisores e recursos afetados e decidir se a mudança será aplicada. A edição deve ser reversível.

## Índice das tarefas

| ID | Entrega | Prioridade | Depende de |
|---|---|---|---|
| [E18](E18.md) · [#1](https://github.com/HayatoG/ronin-engine/issues/1) | Mapear dependências do Santuário | Crítica | Pode começar agora |
| [E19](E19.md) · [#4](https://github.com/HayatoG/ronin-engine/issues/4) | Extrair as regras do Santuário | Crítica | [E18](E18.md) |
| [E20](E20.md) · [#2](https://github.com/HayatoG/ronin-engine/issues/2) | Separar HUD e regras de jogo | Crítica | [E19](E19.md) |
| [E21](E21.md) · [#3](https://github.com/HayatoG/ronin-engine/issues/3) | Definir contratos entre núcleo e jogos | Crítica | [E19](E19.md), [E20](E20.md) |
| [E22](E22.md) · [#6](https://github.com/HayatoG/ronin-engine/issues/6) | Automatizar a CI no GitHub | Crítica | [E18](E18.md) |
| [E23](E23.md) · [#7](https://github.com/HayatoG/ronin-engine/issues/7) | Publicar o contrato do SDK TypeScript 2.0 | Crítica | [E21](E21.md), [E22](E22.md) |
| [E24](E24.md) · [#5](https://github.com/HayatoG/ronin-engine/issues/5) | Implementar cenas e transições | Crítica | [E23](E23.md) |
| [E25](E25.md) · [#8](https://github.com/HayatoG/ronin-engine/issues/8) | Integrar componentes, eventos e estados | Alta | [E23](E23.md) |
| [E26](E26.md) · [#9](https://github.com/HayatoG/ronin-engine/issues/9) | Criar atributos, inventário e crafting | Alta | [E25](E25.md) |
| [E27](E27.md) · [#10](https://github.com/HayatoG/ronin-engine/issues/10) | Conectar missões, diálogos e combate | Alta | [E24](E24.md), [E26](E26.md) |
| [E28](E28.md) · [#11](https://github.com/HayatoG/ronin-engine/issues/11) | Medir apresentação e simulação no M4 | Alta | [E22](E22.md) |
| [E29](E29.md) · [#12](https://github.com/HayatoG/ronin-engine/issues/12) | Implementar iluminação PBR e sombras | Alta | [E28](E28.md) |
| [E30](E30.md) · [#13](https://github.com/HayatoG/ronin-engine/issues/13) | Renderizar água e efeitos atmosféricos | Alta | [E29](E29.md) |
| [E31](E31.md) · [#14](https://github.com/HayatoG/ronin-engine/issues/14) | Simular clima e passagem do tempo | Alta | [E29](E29.md) |
| [E32](E32.md) · [#16](https://github.com/HayatoG/ronin-engine/issues/16) | Escalonar renderização por perfil gráfico | Alta | [E28](E28.md), [E30](E30.md), [E31](E31.md) |
| [E33](E33.md) · [#15](https://github.com/HayatoG/ronin-engine/issues/15) | Migrar skinning para GPU | Alta | [E28](E28.md) |
| [E34](E34.md) · [#17](https://github.com/HayatoG/ronin-engine/issues/17) | Integrar grafos de animação e root motion | Alta | [E33](E33.md), [E25](E25.md) |
| [E35](E35.md) · [#18](https://github.com/HayatoG/ronin-engine/issues/18) | Combinar animação, física e expressão facial | Alta | [E34](E34.md) |
| [E36](E36.md) · [#19](https://github.com/HayatoG/ronin-engine/issues/19) | Construir NavMesh e busca de caminhos | Alta | [E24](E24.md), [E25](E25.md) |
| [E37](E37.md) · [#20](https://github.com/HayatoG/ronin-engine/issues/20) | Dar percepção e rotinas aos NPCs | Alta | [E36](E36.md), [E27](E27.md), [E34](E34.md) |
| [E38](E38.md) · [#21](https://github.com/HayatoG/ronin-engine/issues/21) | Editar terreno e atualizar colisões | Alta | [E25](E25.md) |
| [E39](E39.md) · [#22](https://github.com/HayatoG/ronin-engine/issues/22) | Gerar biomas por seed | Alta | [E38](E38.md) |
| [E40](E40.md) · [#25](https://github.com/HayatoG/ronin-engine/issues/25) | Particionar o mundo em chunks | Alta | [E39](E39.md) |
| [E41](E41.md) · [#23](https://github.com/HayatoG/ronin-engine/issues/23) | Carregar regiões de forma assíncrona | Alta | [E40](E40.md), [E32](E32.md) |
| [E42](E42.md) · [#24](https://github.com/HayatoG/ronin-engine/issues/24) | Persistir mudanças no mundo | Alta | [E41](E41.md), [E27](E27.md) |
| [F14](F14.md) · [#26](https://github.com/HayatoG/ronin-engine/issues/26) | Versionar receitas e componentes do Forge | Alta | Pode começar agora |
| [F15](F15.md) · [#28](https://github.com/HayatoG/ronin-engine/issues/28) | Editar malhas e operar sólidos | Alta | [F14](F14.md) |
| [F16](F16.md) · [#27](https://github.com/HayatoG/ronin-engine/issues/27) | Automatizar UV e pintar materiais | Alta | [F15](F15.md) |
| [F17](F17.md) · [#29](https://github.com/HayatoG/ronin-engine/issues/29) | Automatizar retopologia e assistir rigging | Alta | [F15](F15.md) |
| [F18](F18.md) · [#31](https://github.com/HayatoG/ronin-engine/issues/31) | Gerar colisores e níveis de detalhe | Alta | [F15](F15.md) |
| [F19](F19.md) · [#30](https://github.com/HayatoG/ronin-engine/issues/30) | Gerar famílias de construções e vegetação | Alta | [F14](F14.md), [F16](F16.md), [F18](F18.md) |
| [F20](F20.md) · [#32](https://github.com/HayatoG/ronin-engine/issues/32) | Comparar revisões visuais do Forge | Alta | [F17](F17.md), [F19](F19.md) |
| [S00](S00.md) · [#33](https://github.com/HayatoG/ronin-engine/issues/33) | Montar o editor nativo Ronin Studio | Alta | [E23](E23.md), [E24](E24.md) |
| [S01](S01.md) · [#34](https://github.com/HayatoG/ronin-engine/issues/34) | Sincronizar hierarquia e viewport 3D | Alta | [S00](S00.md) |
| [S02](S02.md) · [#35](https://github.com/HayatoG/ronin-engine/issues/35) | Editar propriedades pelo Inspector | Alta | [S01](S01.md), [E25](E25.md) |
| [S03](S03.md) · [#36](https://github.com/HayatoG/ronin-engine/issues/36) | Integrar catálogo de assets e Forge | Alta | [S00](S00.md), [F14](F14.md) |
| [S04](S04.md) · [#37](https://github.com/HayatoG/ronin-engine/issues/37) | Isolar execução do jogo e console | Alta | [S02](S02.md) |
| [S05](S05.md) · [#38](https://github.com/HayatoG/ronin-engine/issues/38) | Editar timeline e câmeras cinematográficas | Alta | [S04](S04.md), [E34](E34.md) |
| [S06](S06.md) · [#39](https://github.com/HayatoG/ronin-engine/issues/39) | Mostrar métricas no Profiler | Alta | [S04](S04.md), [E28](E28.md) |
| [S07](S07.md) · [#40](https://github.com/HayatoG/ronin-engine/issues/40) | Enviar contexto da seleção aos agentes | Alta | [S02](S02.md), [S03](S03.md), [A00](A00.md) |
| [S08](S08.md) · [#42](https://github.com/HayatoG/ronin-engine/issues/42) | Pré-visualizar propostas de edição | Alta | [S07](S07.md), [F20](F20.md) |
| [S09](S09.md) · [#41](https://github.com/HayatoG/ronin-engine/issues/41) | Aplicar e desfazer mudanças de agentes | Alta | [S08](S08.md) |
| [S10](S10.md) · [#43](https://github.com/HayatoG/ronin-engine/issues/43) | Validar a criação de uma ponte pelo Studio | Alta | [S09](S09.md), [S05](S05.md), [S06](S06.md), [E36](E36.md) |
| [A00](A00.md) · [#45](https://github.com/HayatoG/ronin-engine/issues/45) | Definir orquestração multimodelo no Cairina | Alta | [E23](E23.md) |
| [A01](A01.md) · [#44](https://github.com/HayatoG/ronin-engine/issues/44) | Planejar jogos com o Game Director | Alta | [A00](A00.md) |
| [A02](A02.md) · [#46](https://github.com/HayatoG/ronin-engine/issues/46) | Construir mapas com o World Builder | Alta | [A01](A01.md), [E39](E39.md), [E36](E36.md) |
| [A03](A03.md) · [#48](https://github.com/HayatoG/ronin-engine/issues/48) | Produzir assets com o Asset Artist | Alta | [A01](A01.md), [F20](F20.md) |
| [A04](A04.md) · [#47](https://github.com/HayatoG/ronin-engine/issues/47) | Implementar mecânicas com o Gameplay Engineer | Alta | [A01](A01.md), [E27](E27.md) |
| [A05](A05.md) · [#49](https://github.com/HayatoG/ronin-engine/issues/49) | Coordenar animação, luz e áudio | Alta | [A02](A02.md), [A03](A03.md), [E35](E35.md), [E31](E31.md) |
| [A06](A06.md) · [#50](https://github.com/HayatoG/ronin-engine/issues/50) | Automatizar partidas com o QA Player | Alta | [A04](A04.md), [A05](A05.md) |
| [A07](A07.md) · [#52](https://github.com/HayatoG/ronin-engine/issues/52) | Diagnosticar gargalos com o Performance Engineer | Alta | [A06](A06.md), [E32](E32.md) |
| [A08](A08.md) · [#51](https://github.com/HayatoG/ronin-engine/issues/51) | Persistir decisões e aprender com falhas | Alta | [A06](A06.md) |
| [A09](A09.md) · [#53](https://github.com/HayatoG/ronin-engine/issues/53) | Revisar mudanças com um agente independente | Alta | [A07](A07.md), [A08](A08.md), [F20](F20.md) |
| [A10](A10.md) · [#54](https://github.com/HayatoG/ronin-engine/issues/54) | Fechar o ciclo de autocorreção e build | Alta | [A09](A09.md) |
| [E43](E43.md) · [#55](https://github.com/HayatoG/ronin-engine/issues/55) | Validar a Engine no Windows | Média | [E22](E22.md), [E32](E32.md) |
| [E44](E44.md) · [#57](https://github.com/HayatoG/ronin-engine/issues/57) | Validar a Engine no Linux | Média | [E22](E22.md), [E32](E32.md) |
| [E45](E45.md) · [#56](https://github.com/HayatoG/ronin-engine/issues/56) | Empacotar para três desktops | Média | [E43](E43.md), [E44](E44.md) |
| [E46](E46.md) · [#58](https://github.com/HayatoG/ronin-engine/issues/58) | Criar ferramentas de diagnóstico de distribuição | Média | [E45](E45.md) |
| [E47](E47.md) · [#59](https://github.com/HayatoG/ronin-engine/issues/59) | Prototipar multiplayer cooperativo | Média | [E25](E25.md), [E42](E42.md) |
| [E48](E48.md) · [#61](https://github.com/HayatoG/ronin-engine/issues/61) | Construir Shadows of the Valley | Alta | [A10](A10.md), [E42](E42.md), [E37](E37.md), [S10](S10.md) |
| [E49](E49.md) · [#60](https://github.com/HayatoG/ronin-engine/issues/60) | Validar o jogo e as metas da Engine 2.0 | Alta | [E48](E48.md), [E46](E46.md) |
| [E50](E50.md) · [#62](https://github.com/HayatoG/ronin-engine/issues/62) | Preparar a candidata Ronin Engine 2.0 | Alta | [E49](E49.md) |
