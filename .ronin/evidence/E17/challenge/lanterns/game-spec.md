# A Vigília das Lanternas

O jardineiro partiu antes do ocaso. Um viajante atravessa a alameda das mariposas para guardar a última luz do dia. São três lanternas de seda suspensas sobre flores de pedra. A luz de cada uma cabe em uma respiração.

## Como jogar

Use WASD e mova o mouse para olhar. Aproxime-se de qualquer uma das três lanternas e mantenha E pressionado durante uma respiração curta. O HUD avisa quando há uma lanterna ao alcance e mostra o progresso. Soltar E cedo ou afastar-se interrompe a coleta. Solte e pressione E de novo para recomeçar. Cada lanterna guardada desaparece, soa uma nota e aumenta o total no HUD. Recolha as três em qualquer ordem para concluir a vigília. Esc pausa e R reinicia pelo player.

## Critérios

- Executar em terceira pessoa no jardim de entardecer com o viajante do modelo básico. O caminho de pedra reflete o céu. Pilares de madeira, folhas, cúpulas escuras e luz de âmbar marcam os destinos.
- Modelar peças e superfícies próprias no Forge. Usar um único prefab em três pontos e distinguir cada luz pela identidade da instância. Manter o piso e o personagem originais.
- Validar a interação inicial pelo alvo físico do jogo. Medir a respiração em ticks, sem relógio externo. Uma tentativa interrompida rende zero e nenhum alvo conta duas vezes. Conservar o progresso no estado do jogo.
- Em tests/complete_run.json, provar três coletas distintas e um único evento de vitória na última. Em tests/negative.json, verificar tentativas inválidas e impedir vitória com menos de três. Usar apenas eixos de movimento e o botão de interação, com seed 48291 e 60 Hz.
- Entregar inputs.json, replay v1, verificação pela CLI, captura com HUD e build local host release em dist, reexecutada com os inputs expandidos.
