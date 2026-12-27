# Observar uma cena ou um replay

Trabalhe na cópia criada por `ronin example copy shrine --out shrine`. A unidade é o metro. O início da cena tem tick 0. Um replay usa o contador da gravação inclusive nas trocas de cena.

```bash
cd shrine
ronin observe --scene courtyard --entity reward_chest --camera free --eye=0,1.6,-1.5 --target=0,0.58,-6 --json
ronin observe --scenario complete_run --tick 184 --region=-1,-1,-7,1,2,-5 --limit 10 --json
ronin observe --camera top --entity reward_chest --gpu --json
ronin capture --camera isometric --out .ronin/runs/map.png
ronin sheet --scenario complete_run --ticks 24,137,248,322 --columns 2 --width 640 --height 360 --out .ronin/runs/journey.png
ronin record --scenario complete_run --out .ronin/runs/play.json
ronin capture --replay .ronin/runs/play.json --camera top --tick 137 --out .ronin/runs/a.png
ronin capture --replay .ronin/runs/play.json --camera top --tick 248 --out .ronin/runs/b.png
ronin diff .ronin/runs/a.png .ronin/runs/b.png --entity player --json
```

As vistas `player`, `top`, `isometric`, `overview` e `orthographic` têm posicionamento próprio. A vista `free` de captura ou observação exige os dois vetores de três coordenadas. Na vista superior, −Z aponta para cima. Use câmeras fixas para comparação. `diff` exige resolução e enquadramento idênticos e verifica as imagens, o mapa de IDs e a profundidade com seus arquivos auxiliares ao lado do PNG.

A resposta `result.target` testa o volume em relação aos planos de corte e até 27 segmentos contra os colisores. As classificações são `outside_frustum`, `too_far`, `occluded`, `visible` e `unknown`. Superfícies visuais sem colisão podem mudar a conclusão da imagem. Consulte `--gpu` para medir os pixels efetivamente desenhados em `result.raster` antes da interface. Cada captura salva a área por entidade, o retângulo [x, y, largura, altura] desde o canto superior esquerdo, a matriz, o tick e os hashes dos buffers. Uma máscara usa a união das duas silhuetas pelo nome persistente. Duas silhuetas vazias produzem `comparable=false`. O perfil Metal admite diferença de um nível em cada canal de 8 bits e exige a máscara exata. Pares mistos ou sem calibração têm tolerância zero. O comando de comparação relata `result.comparison.changed` inclusive para mudanças esperadas.

O bloco `geometry` separa penetrações de caixas, posição em relação ao piso, limites do HUD e folga do portão. Os avisos de enquadramento em `heuristics` dependem do contexto. `observe` não grava imagens. `sheet` grava somente a folha composta. Somente `capture` pede todos os arquivos auxiliares.

## Sessões de agente

Em `ronin_observe`, envie `region` como seis números, mínimos XYZ e máximos XYZ, em coordenadas globais. A inclusão considera a origem de cada entidade. O recorte reduz o estado a cena, tick e digest. Os eventos da sessão usam um cursor independente. Reenvie o último `cursor` para ler os seguintes. Se o cursor enviado for menor que `truncated_before`, parte do histórico expirou. Use `offset` e `limit` de 1 a 100 registros por página até `next_offset` se tornar nulo. As listas de entidades e de nós do Forge também usam essa paginação. As respostas padrão ficam em 64 KiB. Use `ronin forge inspect --asset garden --recipe` para pedir o documento completo localmente.

```json
{"request_id":"look-1","project_id":"courtyard","session_id":"playing","region":[-1,-1,-7,1,2,-5],"offset":0,"limit":5,"cursor":0,"entity":"reward_chest","camera":"free","eye":[0,1.6,-1.5],"target":[0,0.58,-6]}
```

Na pasta da Engine, `cargo xtask test-spatial` verifica o diagnóstico CPU sem janela. `RONIN_OBSERVE_GPU=1 cargo xtask test-spatial` também lê os IDs e verifica a restauração da imagem na mesma câmera. A opção `RONIN_SAVE_EVIDENCE=1` nesse teste preserva apenas a falha, a correção, suas máscaras e a folha solicitada.
