# ADR 007 · Separar a simulação, o player instalado e o SDK de autoria

**Decisão adotada para a distribuição local em macOS arm64.**

## Contexto

O agente precisa criar e modificar projetos, recompilar regras e inspecionar recursos. O jogador precisa mover a pasta do jogo, iniciar a partida sem ferramentas de desenvolvimento e conservar o progresso ao trocar uma versão compatível. As duas experiências precisam aplicar as mesmas regras de jogo.

## Fronteiras

| Camada | Responsabilidade | Contrato |
|---|---|---|
| `ronin-game` e simulação | Avançar regras, física, animação e estado por tick, restaurar um save e emitir eventos de apresentação | Projeto preparado, cena, seed e entradas lógicas. A execução headless dispensa janela, dispositivo gráfico e áudio. |
| `ronin-player` | Localizar a instalação pelo executável, verificar o pacote, abrir a partida e cuidar da janela, controles, HUD, áudio e arquivos de usuário | Par GLB e manifesto pelo leitor runtime, script em QuickJS e dados da cena. O player e `ronin play` compartilham o laço desktop. |
| `RoninSDK` | Fornecer CLI, MCP, schemas, exemplos, SDK TypeScript, compilador, biblioteca do Forge e o executável que acompanha o jogo | A CLI usa a ponte de autoria e valida cada revisão antes de montar uma distribuição. Node é uma dependência do host de autoria. |

A árvore normal do player exclui o compilador, os módulos de autoria do Forge, o servidor de agentes e as ferramentas de teste. A presença do player no kit permite montar um jogo sem recompilar a Engine. O sentido da dependência é do kit para o player.

## Da autoria ao jogo

1. A ferramenta lê uma revisão do projeto, resolve a cena de entrada e expande os prefabs. Seleciona os assets referenciados por `Renderable` e confere a preparação de cada fonte com o par de execução.
2. Uma pasta privada recebe a cena resolvida, os pares validados, o script compilado sem mapa de origem, a configuração, o player e os avisos. A montagem exclui cenários de teste, cenas alternativas, receitas, código TypeScript, histórico e cache.
3. A ferramenta gera `manifest.json` com plataforma, versões, caminhos relativos, tamanhos e hashes. Grava em `checksums.blake3` o selo do manifesto. Antes de expor a pasta, verifica os arquivos, reabre o jogo e testa a VM. O recibo inclui as revisões e o hash do manifesto.
4. Na inicialização do jogo instalado, o player confere a instalação ao lado do executável antes de executar o script. `--root` não pode redirecionar uma instalação verificada. Projetos de desenvolvimento e prévias com Rust ou TypeScript conservam o caminho anterior. A entrega com JavaScript exige o selo.
5. Saves ficam na pasta do usuário identificada pelo ID do projeto. O número de entrega é separado da revisão lógica. A troca de pasta com conteúdo equivalente preserva a possibilidade de retomada sob as [regras de migração](../migrations.md).

## Consequências e revisão da decisão

O pacote fica independente da rede e das fontes privadas. Alterar regras ou incluir outras cenas exige remontar e testar a entrega. O controle de integridade tem custo de leitura no início. A confiança na origem do binário e os direitos de distribuição exigem verificações adicionais.

O teste de instalação separa o uso do SDK da execução do jogo. Ele confere a árvore normal do player, move as instalações, executa as duas jornadas em Metal e verifica a atualização compatível e as falhas por recurso ausente e manifesto adulterado. O teste do kit recompila os exemplos e cria um projeto fora do checkout. Consulte os guias de [instalação](../kit.md), [distribuição](../package.md) e [dependências](../dependencies.md).

Reavalie a fronteira ao incluir outra plataforma, múltiplas cenas na distribuição, extensões nativas de terceiros, atualizações incrementais ou assinatura de origem. Cada mudança requer repetir o ensaio do player sem ferramentas de autoria e o do SDK em diretório separado.
