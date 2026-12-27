# Medições de referência em macOS arm64

## Ambiente e método

Mac16,12 com Apple M4, 16 GiB de memória unificada, dez CPUs lógicas, macOS 27.3.1 e alimentação externa. Cada relatório inclui plataforma, revisão dos assets, cenário, seed e hash BLAKE3 do executável. A [receita de reprodução](profiling.md) descreve as métricas e o comando de comparação.

A referência gráfica usou o executável de `2bcfb80` em release, Metal, 1280 × 720 reais, qualidade de referência e sombras de 2048 × 2048. O hash começa com `c0bfc7b790a0`. Cada teste aqueceu por 30 s antes de três janelas de 60 s. Os totais de ciclos e de trocas incluem o aquecimento. O número de quadros e os percentis da tabela usam apenas as três janelas medidas.

Uma interrupção do acesso ao SSD USB invalidou a primeira tentativa de medir as trocas de asset. O processo perdeu o diretório e a saída. O Git passou em `fsck --full`. As cargas de edição e de cena vazia foram reiniciadas a partir da cópia do binário e dos exemplos no disco interno. A tabela inclui somente execuções completas.

## Pátio e cargas de diagnóstico

O Pátio apresentou 10.801 quadros em 180 s com a janela nativa e leitura de timestamps. O intervalo médio de 16,67 ms esconde variação. Nas três janelas o p95 ficou em 19,78, 19,78 e 19,79 ms, acima do orçamento inicial. A aquisição da superfície levou 9,20 ms no p95 e a apresentação levou 0,26 ms. A espera pela conclusão da GPU inclui o custo de leitura e se sobrepõe à execução das sombras e da cena. Por isso não se devem somar essas colunas.

Na grade de 256 baús, o renderizador agrupou 7.424 instâncias de partes em 31 chamadas e desenhou 279.552 triângulos de cena por quadro. Na carga de edição houve 2.100 trocas e o p95 do trabalho de preparação e substituição ficou em 7,48 ms por quadro. O tempo médio foi de 1,32 ms incluindo quadros sem edição. O passo da simulação é contabilizado separadamente. Nas cargas fora da tela, o laço também inclui uma pausa para limitar a frequência a 60 Hz e pode retomar depois do prazo. O intervalo observado inclui essa pausa.

Os tempos abaixo estão em ms. RSS é o pico amostrado da memória residente em MiB. O traço indica a consulta de GPU desativada.
