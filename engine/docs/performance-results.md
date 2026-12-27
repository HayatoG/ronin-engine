# Medições de referência em macOS arm64

## Ambiente e método

Mac16,12 com Apple M4, 16 GiB de memória unificada, dez CPUs lógicas, macOS 27.3.1 e alimentação externa. Cada relatório inclui plataforma, revisão dos assets, cenário, seed e hash BLAKE3 do executável. A [receita de reprodução](profiling.md) descreve as métricas e o comando de comparação.

A referência gráfica usou o executável de `2bcfb80` em release, Metal, 1280 × 720 reais, qualidade de referência e sombras de 2048 × 2048. O hash começa com `c0bfc7b790a0`. Cada teste aqueceu por 30 s antes de três janelas de 60 s. Os totais de ciclos e de trocas incluem o aquecimento. O número de quadros e os percentis da tabela usam apenas as três janelas medidas.

Uma interrupção do acesso ao SSD USB invalidou a primeira tentativa de medir as trocas de asset. O processo perdeu o diretório e a saída. O Git passou em `fsck --full`. As cargas de edição e de cena vazia foram reiniciadas a partir da cópia do binário e dos exemplos no disco interno. A tabela inclui somente execuções completas.

## Pátio e cargas de diagnóstico

O Pátio apresentou 10.801 quadros em 180 s com a janela nativa e leitura de timestamps. O intervalo médio de 16,67 ms esconde variação. Nas três janelas o p95 ficou em 19,78, 19,78 e 19,79 ms, acima do orçamento inicial. A aquisição da superfície levou 9,20 ms no p95 e a apresentação levou 0,26 ms. A espera pela conclusão da GPU inclui o custo de leitura e se sobrepõe à execução das sombras e da cena. Por isso não se devem somar essas colunas.

Na grade de 256 baús, o renderizador agrupou 7.424 instâncias de partes em 31 chamadas e desenhou 279.552 triângulos de cena por quadro. Na carga de edição houve 2.100 trocas e o p95 do trabalho de preparação e substituição ficou em 7,48 ms por quadro. O tempo médio foi de 1,32 ms incluindo quadros sem edição. O passo da simulação é contabilizado separadamente. Nas cargas fora da tela, o laço também inclui uma pausa para limitar a frequência a 60 Hz e pode retomar depois do prazo. O intervalo observado inclui essa pausa.

Os tempos abaixo estão em ms. RSS é o pico amostrado da memória residente em MiB. O traço indica a consulta de GPU desativada.

| Carga | Quadros | p50 | p95 | p99 | CPU p95 | GPU p95 | Espera de leitura p95 | RSS |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| [Pátio na janela](../../.ronin/evidence/E15/complete_run-desktop.json) | 10.801 | 16,72 | 19,78 | 21,29 | 5,01 | 8,98 | 11,82 | 139,62 |
| [256 baús](../../.ronin/evidence/E15/chests_256-offscreen.json) | 9.559 | 19,06 | 23,74 | 26,93 | 6,43 | 10,32 | 12,16 | 47,02 |
| [Trocas de asset](../../.ronin/evidence/E15/hot_swap-offscreen.json) | 8.867 | 20,92 | 29,78 | 31,81 | 8,73 | 3,75 | 5,88 | 38,75 |
| [Cena vazia](../../.ronin/evidence/E15/empty-offscreen.json) | 8.649 | 20,95 | 24,60 | 26,00 | 1,11 | 2,55 | 4,91 | 34,53 |
| [Pátio sem leitura](../../.ronin/evidence/E15/complete_run-control.json) | 10.801 | 16,69 | 17,50 | 17,93 | 4,95 | — | — | 121,44 |

A GPU foi a maior fase individual por tempo médio nas quatro medições com timestamps. Na janela, a espera pela leitura foi a maior espera média. No teste com baús também predominou essa espera. Nas trocas e na cena vazia, o tempo médio fora dos trechos instrumentados ficou em 14,38 e 17,07 ms, incluindo a pausa no laço.

O controle na revisão posterior, sem aguardar os timestamps, manteve a apresentação FIFO, as sombras e a resolução. O p95 ficou em 17,50, 17,49 e 17,51 ms. A CPU gastou em média 2,30 ms preparando recursos, e a aquisição da superfície passou a ser a maior espera, 12,43 ms em média. O controle também inclui as mudanças de CPU abaixo. A comparação sugere influência da instrumentação e da apresentação sobre a cadência, sem isolar causalmente cada mudança. Não houve atraso acumulado na simulação. O p95 observado ainda excede o alvo de 16,67 ms.

## Comparação da simulação em CPU

Comparamos `2bcfb80` com `9baf721`, executável `4c617fea43a0…`, em release no mesmo equipamento e com os mesmos projetos. O segundo mantém em cache a parte estável da serialização canônica do mundo entre publicações de mudanças. A leitura do próprio executável para identificar o perfil passou a ser incremental. A redução de RSS perto do tamanho do arquivo de 31 MiB inclui esse efeito da instrumentação.

Cada linha usa as medianas de três pares alternados, com um ciclo de aquecimento e 20 ciclos medidos por execução. O p95 é a duração de um ciclo completo em ms. RSS é o pico amostrado em MiB. A última coluna identifica a maior fase por tempo médio na primeira execução após a mudança. Os [pares de medições](../../.ronin/evidence/E15/cpu/pairs.json) e os [relatórios da primeira série](../../.ronin/evidence/E15/cpu/) registram o detalhe.

| Carga | Ticks/s antes | Ticks/s depois | p95 antes | p95 depois | RSS antes | RSS depois | Maior fase |
|---|---:|---:|---:|---:|---:|---:|---|
| Pátio | 8.800 | 9.904 | 43,071 | 37,087 | 50,52 | 19,28 | Digest |
| Trocas de asset | 2.377 | 2.449 | 52,395 | 49,811 | 49,59 | 18,33 | Preparação e troca |
| Cena vazia | 98.913 | 102.363 | 1,313 | 1,245 | 45,70 | 14,58 | Digest |
| 256 baús | 1.685 | 19.071 | 77,669 | 6,419 | 53,61 | 21,97 | Reabertura |

Os digests de cada sequência coincidiram nas seis execuções da mesma carga. A grade estática passa a reaproveitar o trabalho de serialização até o fim do ciclo de 120 ticks. O custo relativo de reiniciar a cena ficou dominante. No Pátio também houve uma série em que a fase JS superou o digest. Nenhum aumento de tempo ou memória acima de 20% se repetiu nos três pares. Na grade, o p95 do controlador no primeiro par subiu de 84 para 125 ns e a relação foi 1,0 nos dois seguintes. As taxas de simulação incluem instrumentação e reinícios, sem renderização ou áudio.

## Edições, sessão e isolamento

Na [verificação em release](../../.ronin/evidence/E15/smoke.json), a posição de um dos 256 baús mudou 20 vezes. O p95 de passo e extração foi de 1,63 ms. As imagens e IDs mudaram sem nova geometria, decodificação de textura ou alocação de buffers. Em 20 consultas aquecidas à sessão local, o p95 foi de 19,54 ms e 3.328 bytes. Dez consultas pediram páginas de três itens e receberam cursor. As demais selecionaram uma entidade. Os valores excluem transporte e inferência.

Na [prova de jobs](../../.ronin/evidence/E15/jobs.json), a seed 91071 produziu dez asserções equivalentes no processo principal e no worker. O segundo job válido sobreviveu ao cancelamento concorrente. Houve também timeout e falha de asserção deliberados. Os [16 arquivos](../../.ronin/evidence/E15/workers/r18-3zPXId/) preservam os resultados. A verificação usou o isolamento do macOS sem serviço remoto. Para repetir, consulte o [contrato de jobs](jobs.md).
