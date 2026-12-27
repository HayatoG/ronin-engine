# A Vigília das Lanternas

Ao cair da noite, um viajante guarda as últimas brasas do jardim. Há três lanternas de papel pela praça. Cada luz alimenta um dos três medalhões no pórtico. Quando os três voltarem a brilhar, a vigília termina.

## Partida

- Caminhe com WASD e oriente a câmera com o mouse. Ao se aproximar de uma lanterna, pressione E uma vez para recolhê-la. Solte a tecla antes de tentar de novo.
- Escolha a ordem. Os três pontos têm nomes próprios, Flor, Maré e Lua. O HUD indica a contagem, a coleta disponível e o resultado. Se o viajante tentar longe demais, recebe uma pista de distância.
- Cada coleta remove uma única lanterna e ilumina seu medalhão. Nenhuma coleta depende de tempo ou de ordem. O jogo termina ao obter a terceira luz distinta. Esc pausa e R recomeça a partida no jardim.
- O cenário combina o viajante e o jardim de third-person com arquitetura, luzes e peças de jardim próprias modeladas no Forge. O céu do entardecer e as lanternas têm cores próprias de emissão.

## Critérios de aceitação

As duas partidas usam a cena main, seed 48291, passo de 60 Hz e somente deslocamentos e botões do jogador. Em complete_run, recolher as três lanternas e vencer uma única vez, sem vitória antes da última coleta. Em negative, apertar E à distância e repetir a interação onde uma luz já saiu. Mesmo com duas coletas legítimas, não pode haver terceira luz nem vitória. A prévia local deve reproduzir a sequência da vitória no player e devolver o mesmo resumo determinístico da simulação.
