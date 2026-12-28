# Alcance e limites da versão local

## Onde houve validação

O perfil desktop verificado é **macOS arm64 em Apple M4 com Metal**. O Santuário e A Vigília das Lanternas abriram em janela e chegaram à vitória com entradas gravadas. O teste dos pacotes usou pastas com espaços e Unicode, dados de usuário temporários na conta existente, PATH vazio, áudio desligado e bloqueio de rede e de acesso ao checkout nos processos testados. O SDK instalado usou Node no PATH. O teste preservou os serviços gráficos da sessão.

- Linux, Windows, macOS Intel, outras GPUs e outras versões do sistema aguardam ensaio nativo. A presença de código para Vulkan ou DX12 não confirma suporte nessas plataformas.
- A instalação é uma pasta local, sem instalador, notarização, assinatura de distribuição ou publicação. Use apenas executáveis de origem confiável. Um checksum fornecido junto ao pacote permite detectar danos. Quem puder substituir o pacote inteiro também poderá trocar esse checksum.
- O HUD foi exercitado em 1280 × 720, 1920 × 1080 e 1024 × 768. O teste de controle usou entradas sintéticas. Falta validação com um controle físico. O áudio foi verificado separadamente na versão de desenvolvimento. Use `--silent` para dispensar o dispositivo de áudio.

## Simulação e imagem

A simulação avança em passos de 1/60 s. `ronin test --scenario complete_run --headless --json` nos exemplos e `ronin-player --headless --frames 60 --json` permitem conferir a lógica sem janela ou GPU. Capturar imagens e medir visibilidade com `--gpu` exige um adaptador gráfico, inclusive fora da tela. `E_NO_RENDER_ADAPTER` indica que a inicialização falhou.

O renderizador usa uma luz direcional, mapa de sombras de 2048 × 2048 e materiais com um conjunto de UV compartilhado pelos mapas de cada material. O personagem é deformado na CPU para apresentação. A comparação do caminho de compute com a referência cobre poses amostradas. A janela interpola a câmera. Uma captura de tick usa a pose fixa e pode diferir da vista suavizada.

Na [observação espacial](observation.md), até 27 segmentos verificam a obstrução por colisores. Um objeto visual sem colisor pode esconder o alvo. Para confirmar os pixels efetivamente desenhados, use o mapa de IDs anterior ao HUD. Compare capturas de mesmo tamanho e enquadramento. A calibração Metal aceita um nível por canal de oito bits e exige máscara exata. Duas máscaras vazias impedem a comparação.

### Desempenho de referência

No ensaio E15, o Pátio em release usou 1280 × 720 reais, apresentação FIFO, sombras, 16 GiB de memória unificada e alimentação externa. Após 30 s de aquecimento, três janelas de 60 s mediram os seguintes intervalos entre quadros.

| Configuração | p50 | p95 | p99 |
|---|---:|---:|---:|
| Com leitura dos timestamps da GPU | 16,72 ms | 19,78 ms | 21,29 ms |
| Controle posterior sem leitura | 16,69 ms | 17,50 ms | 17,93 ms |

Os dois p95 superam o orçamento de 16,67 ms. A cadência de 60 quadros por segundo não é garantida. O controle também incorporou mudanças na CPU. A diferença não isola o custo dos timestamps. O p95 de GPU com leitura foi de 8,98 ms para as passagens de sombra e cena, excluindo o HUD e a apresentação. A espera de leitura se sobrepõe à execução da GPU. Somar esses tempos contaria parte do intervalo duas vezes.

A simulação do Pátio sem imagem ou áudio alcançou mediana de 9.904 ticks/s em três séries de 20 jornadas. Esses valores dependem do equipamento, da revisão e da carga. Repita a [medição](profiling.md) no jogo real. A estimativa de memória gráfica cobre buffers e texturas gerenciados pelo renderizador. RSS e recursos gráficos podem compartilhar a mesma memória física.

## Scripts e confiança

A autoria normal, incluindo `check`, compilação e build, pressupõe projetos confiáveis. O perfil TypeScript estrito admite imports estáticos do SDK e de módulos locais sob `src/`. O player usa um programa ES2020 compilado. A pasta de prévia pode incluir fontes e mapas de origem. A [distribuição de release](package.md) aceita projetos TypeScript, resolve a cena inicial e os destinos alcançáveis e inclui a união dos recursos usados. Projetos Rust exigem uma montagem nativa separada. O JavaScript e os dados instalados permanecem legíveis. Mantenha credenciais fora do conteúdo.

Se o player indicar `E_PACKAGE_MISSING` ou `E_PACKAGE_INTEGRITY`, restaure a pasta completa a partir de uma entrega confiável. Preserve o save fora dela. O player aceita `--root` para projetos de desenvolvimento. Em uma instalação verificada, o caminho precisa corresponder ao próprio `Content/`.

A VM QuickJS recebe JSON e expõe callbacks síncronos. A lógica usa o tick e o gerador de números da simulação. Ela não recebe acesso direto a arquivos, processos, rede, relógio do host ou módulos externos. Os limites incluem 8 MiB de heap da VM, 256 KiB de pilha, script de 512 KiB, 128 KiB de entrada e 64 KiB de resposta, até 128 comandos por chamada e profundidade JSON de 24. No macOS a interrupção cooperativa usa 100 ms de CPU para carga e 25 ms por chamada, com um segundo prazo de tempo decorrido dez vezes maior. Veja os [limites da API](../sdk/README.md).

Para avaliar um cenário desconhecido **já compilado**, use `ronin sandbox --scenario complete_run --json`, substituindo o ID conforme o projeto. No macOS, o processo filho usa `/usr/bin/sandbox-exec`, ambiente limpo e cópia seletiva de leitura. O teste verifica uma leitura externa e uma escrita interna proibidas. O pai limita o filho a 15 s e 2 MiB de saída. Sem o mecanismo de isolamento, a operação falha com `E_SANDBOX_UNAVAILABLE`. O isolamento desse comando não se estende a outros comandos, à compilação ou à execução habitual do player. Os [jobs locais](jobs.md) têm prazos e limites próprios. O limite do heap da VM não limita toda a memória residente do processo.

## Agentes e automação

O SDK fornece ferramentas locais para um agente externo. A escolha e a execução do modelo de IA pertencem ao cliente. O jogo instalado dispensa IA e serviços remotos. O ensaio de criação demonstra um fluxo com os modelos de projeto, comandos e cenários disponíveis. As asserções verificam comportamentos definidos. Qualidade artística, diversão e cobertura de outros jogos exigem avaliação própria.

O MCP usa entrada e saída padrão. O RPC persistente usa sockets locais Unix. Cada servidor admite até oito mundos, 1.800 entradas pendentes por sessão, pedidos de 4 MiB e respostas de ferramenta de 64 KiB. Use paginação e consulte o estado após cancelar um avanço. Ticks já concluídos permanecem aplicados. A inatividade padrão é de cinco minutos e encerrar o processo descarta os mundos em memória. Registre replays e edições antes de fechar.

`--read-only` limita operações de autoria. A abertura do projeto ainda pode recuperar uma gravação anterior do diário. Esse modo não fornece isolamento do sistema operacional. Consulte [os contratos dos agentes](agents.md) e as [regras de compatibilidade](migrations.md) antes de automatizar alterações.
