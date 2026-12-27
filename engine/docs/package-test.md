# R19 · Verificação do player instalado

Execute a partir de `engine/`, em uma sessão gráfica do macOS com Metal, acesso a `/usr/bin/sandbox-exec` e o ambiente de desenvolvimento preparado. A compilação e a instalação do kit de desenvolvimento pertencem à etapa de autoria.

```sh
cargo xtask package-smoke
```

O comando também valida o kit de desenvolvimento em uma etapa separada. A parte R19 usa o diretório de binários release escolhido pela tarefa, inclusive quando `CARGO_TARGET_DIR` está configurado. A prova abre quatro janelas em sequência. Deixe que os roteiros terminem. Cada processo do player tem limite de 90 segundos.

## Como o teste decide se o pacote está completo

1. `cargo tree --locked --offline --edges normal -p ronin-player` identifica as dependências do executável. A prova exige o leitor runtime e os sistemas de jogo e recusa dependências de autoria como Forge, compilador, SDK, CLI, MCP e ferramentas de testes.
2. Para cada exemplo, `courtyard` e `lanterns`, a tarefa prepara uma cópia temporária em `/private/tmp`, fora do repositório e da pasta pessoal. Adiciona marcadores privados em arquivos de configuração, cache e autoria. Executa `ronin --root <projeto> build --target host --release --out <destino> --game-version 1.0.0 --json` e move a pasta gerada para um caminho com espaços, acentos e o caractere 桜.
3. A lista de recursos exigidos vem dos componentes `Renderable` da cena inicial com prefabs resolvidos. O teste enumera a instalação em disco e só aceita o player, conteúdo runtime, instruções, licenças, manifesto e checksums. Recusa arquivos extras, links, marcadores privados em texto e mapas de fontes no script. Confere o BLAKE3 do executável com a versão compilada, cada tamanho e hash contra o manifesto, os pares de recursos contra o inventário runtime e o hash do manifesto contra `checksums.blake3`.
4. O roteiro `tests/complete_run.json` de cada projeto produz uma sequência de `InputFrame` armazenada fora do pacote. O executável recebe `--inputs`, `--silent`, `--expect-victory`, `--save-at 130` e `--json`. A prova exige apresentação de quadros via Metal, validação da versão instalada e vitória ao fim dos ticks do roteiro. O áudio fica desativado nesta verificação.

## Isolamento e atualização

O perfil [offline.sb](../xtask/src/package_smoke/offline.sb) afeta somente o subprocesso em teste. Bloqueia a rede, a criação de subprocessos, a execução de ferramentas externas, o acesso ao repositório, projeto, diretório de binários e pasta pessoal original e a escrita na instalação. Um processo de controle lê o `LEIA-ME.txt` instalado e recebe acesso negado aos arquivos do projeto e do repositório. O player parte de uma pasta vazia, com ambiente reconstruído, `PATH` apontando para um diretório vazio, `TMPDIR` próprio e `HOME` e `CFFIXED_USER_HOME` temporários. Os serviços gráficos da sessão permanecem disponíveis. Esse isolamento testa dados de usuário limpos na conta existente. Nenhuma conta é criada e a configuração de rede da máquina permanece intacta.

O save padrão fica em `~/Library/Application Support/Ronin/<id>/save.json` sob o perfil temporário. O primeiro processo salva no tick 130, antes da vitória. A tarefa gera o pacote 1.0.1 para o mesmo conteúdo, confere a revisão runtime e os bytes de `Content/`, retira a instalação anterior para uma área inacessível e instala a atualização. O segundo processo usa `--load` e continua o roteiro a partir do save principal. A comparação exige o mesmo estado final e o hash original do arquivo de progresso. A compatibilidade verificada cobre atualizações sem mudança de gameplay.

Por último, dois processos em modo headless comprovam a rejeição de um GLB ausente (`E_PACKAGE_MISSING`) e de uma mudança de versão no manifesto sem atualizar o checksum (`E_PACKAGE_INTEGRITY`). O teste repõe os bytes e verifica novamente o inventário e o save. BLAKE3 permite detectar esses danos. A distribuição é local, sem assinatura de autenticidade ou publicação.

O JSON de R19 inclui a plataforma, a árvore de crates runtime, os inventários, o hash da política, os dados das duas sessões e os erros observados por jogo. As pastas de teste são temporárias. Somente a combinação de sistema, arquitetura e backend registrada por uma execução bem-sucedida recebe evidência de desktop. Em outros sistemas a prova retorna `E_SANDBOX_UNAVAILABLE`.
