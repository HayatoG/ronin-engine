# ADR 006 · Reprodução e ordem de contatos

## Decisão

O histórico registra inputs e digests autoritativos por tick. A identidade inclui o código da simulação, compilador, alvo, opções de compilação, lock do workspace e dados do jogo. A CLI e o player compatíveis podem ler o mesmo arquivo. Os adaptadores não entram na identidade da simulação. O modo estrito rejeita mudança no cabeçalho e para no primeiro digest divergente. Um replay pode abranger várias cenas, com ticks globais e ticks locais separados. O código não incorpora conteúdo externo na gravação. Uma edição ao vivo após o primeiro tick invalida o histórico da sessão.

## Falha observada

Na cena narrow_gate, recarregar um save do tick 175 dava a mesma posição até 181. Em 182 a distância em Z mudou cerca de 0,000156 m na colisão simultânea da cápsula com os pilares. A simulação desde a origem continuou coincidente. A árvore espacial incremental podia visitar os dois candidatos em ordem diferente ao reconstruir os corpos.

O controlador passou a consultar uma árvore na ordem de criação dos colisores, construída com as formas atuais. Ela é reutilizada enquanto os colisores permanecem estáticos. Inserção, remoção, movimento cinemático ou passo com corpos dinâmicos invalidam o índice. A primeira tentativa ordenou pelo nome da peça e deixou de registrar o contato com a folha fechada. A ordem dos identificadores de criação preservou a ordem natural dos colisores de cada asset, resolvendo também essa regressão. O solver mantém sua própria árvore. A cápsula, os pilares e a margem continuam com as medidas originais.

## Consequências

`cargo xtask test-resume` compara cada observação de duas retomadas com a referência contínua por 755 e 847 ticks, inclusive com contato persistente, troca de cena, temporizador TypeScript e caminhada. É evidência para esses casos e esse alvo. O estado completo do solver não fica no save. A busca temporal mantém a origem como único ponto confiável e informa o trabalho em ticks. O custo é linear na posição solicitada.

Veja a [primeira diferença](../../../.ronin/evidence/E12/first-failure.json) e o [procedimento de reprodução](../replay.md).
