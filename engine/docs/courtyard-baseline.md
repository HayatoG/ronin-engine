# E18 · Dependências do Santuário

Base [70184fa](https://github.com/HayatoG/ronin-engine/tree/70184fac264c5a7f245081c104f733d24442dc01/engine). Linhas da revisão de partida, em `engine/crates/ronin-*/src/`. A classificação agrupa as referências pelo código que decide o comportamento. As chaves de mapas, teclas, assinaturas de arquivo e a operação matemática `conjugate` não representam itens do jogo.

| Arquivo e linhas | Classe | Responsável na base | Destino |
|---|---|---|---|
| game/rules.rs 9–20, 41–62 | Dados | Flags, inventário, travessia e contadores de porta e tampa | Estado do jogo e clipes por entidade |
| game/rules.rs 66–93 | Regra | Seleção por distância, visibilidade e exceções por nome | Alcance e visibilidade no núcleo, disponibilidade e altura do alvo configuradas pelo jogo |
| game/rules.rs 94–123 | Regra | Alternativa Rust para pegar chave, abrir portão e baú, entregar selo | Script em `examples/courtyard/src/main.ts` |
| game/lib.rs 94–106, 132 | Dados | Avanço e publicação das fases dos dois objetos | Animação de cada entidade e seus colisores |
| game/lib.rs 135–152 | Regra | Teste de cruzamento em coordenadas locais e emissão de gate_crossed | A física sinaliza a passagem orientada. O jogo escolhe qual passagem avança a história |
| game/lib.rs 160–180 | Regra | Ocultação da chave, origem e alvo do evento | O script decide a remoção. O motor transporta origem e alvo |
| game/level.rs 63–124, 181–201, 259–289, 342–359 | Regra | Seleção de clipes por ID e medição do vão entre pilares | Animator e geometria de cada passagem no nível |
| game/script.rs 80–90, 150–176 | Dados | Conversão dos nomes especiais em flags e itens | Mapas do contexto de script |
| game/save.rs 55–96 | Regra | Validação do inventário, ordem, clipes e chave coletada | Invariantes da história no jogo, integridade de estado e referências no leitor |
| ui/lib.rs 23–33, 87–181, 213–260, 276 | Apresentação | Model::game escolhe o tema pela cena de entrada e traduz estado em texto, ícones e ações | Tema explícito no projeto e modelo preenchido pelo jogo |
| ui/art.rs 78–263, 280–423, 424–531 | Apresentação | Brasão, título, chave, selo e legendas | Recursos e rótulos do pacote. Desenho e foco na UI |
| ui/project.rs 12–44, 148–233 | Apresentação | Segundo tema deriva objetivo e inventário do jogo | Consumir o mesmo contrato de apresentação |
| game/level.rs 378+, game/save.rs 391+, game/timings.rs 39+, ui/tests.rs | Dados de teste | Exemplos reais em ensaios de colisão, save, tempos e layout | Testes de integração e casos genéricos no núcleo |

## Percursos de referência

O CLI do SDK local 1.0.0-rc.1 executou os três cenários sem janela no macOS arm64 com seed 48291. Cada gravação reproduziu estritamente o estado final do teste. O [relatório](../../.ronin/evidence/E18/reference.json) registra eventos em ordem, posições, primeiro contato com o portão, asserções e estado final.

| Gravação | Resultado |
|---|---|
| [complete_run](../../.ronin/evidence/E18/complete_run.replay.json) | Chave no tick 24, portão em 62, passagem em 157, selo em 248 e entrega no altar em 322. Sem contato com o portão. Vitória e inventário vazio no tick 360. |
| [locked_gate](../../.ronin/evidence/E18/locked_gate.replay.json) | Abertura recusada em 10. Sem contato, portão fechado no tick 120. |
| [narrow_gate](../../.ronin/evidence/E18/narrow_gate.replay.json) | Vão de 0,65 m. Contato com o pilar esquerdo em 137. Sem passagem, coleta de selo ou vitória. |

Para repetir na revisão de partida, use uma cópia temporária do projeto e uma pasta de saída vazia. O replay estrito exige o mesmo perfil e a mesma revisão. Para comparar outra versão use a sequência de entradas gravada e confira eventos, contatos e estado lógico.

```sh
work=$(mktemp -d)
cp -R engine/examples/courtyard "$work/game"
ronin="$PWD/engine/dist/RoninSDK/bin/ronin"
for name in complete_run locked_gate narrow_gate
do
  "$ronin" --root "$work/game" test --scenario "$name" --seed 48291 --headless --json
  "$ronin" --root "$work/game" record --scenario "$name" --out "$work/$name.replay.json" --json
  "$ronin" --root "$work/game" replay "$work/$name.replay.json" --json
done
```
