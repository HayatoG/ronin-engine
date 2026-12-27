# Santuário do Ronin

Em terceira pessoa, recupere o selo do pátio e entregue-o ao altar. A regra de vitória exige pegar a chave, abrir e atravessar fisicamente o portão, abrir o baú e entregar o selo nessa ordem. E interage e WASD move. R reinicia.

## Critérios mensuráveis

- A simulação roda a 60 Hz com seed 48291. O herói começa em [0,0,4], voltado para −Z, com raio 0,35 m, altura 1,80 m e velocidade 3 m/s. A margem da passagem é de 0,02 m por lado.
- A fixture locked_gate começa já perto da porta e sem chave. A tentativa deve produzir uma recusa, sem abrir a folha nem vencer.
- A jornada complete_run congela os inputs para 360 ticks. A porta de 0,90 m permite a passagem e a entrega de um selo. Interações repetidas e recarga da partida preservam a contagem.
- Na variante narrow_gate a largura de 0,65 m impede fisicamente a travessia após a abertura. Preserve o jogador, as colisões, as regras e as entradas ao corrigir o vão. A largura mínima é de 0,74 m. Compare a mesma sequência com apenas a receita narrow e seus derivados alterados.
- Verifique os objetivos, o aviso de interação, o som e a tela de vitória. Os testes registram presença e posição dos elementos. A avaliação estética é humana.

## Verificação

```sh
ronin check --json
ronin test --scenario locked_gate --json
ronin test --scenario narrow_gate --json
ronin test --scenario complete_run --json
ronin play
```

