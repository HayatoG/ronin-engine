# 0003 · Verificações locais · 27/12/2026

O programa confere a raiz no diretório de execução, inclusive com cache de compilação compartilhado. O comando de status não escreve no controle. Cada execução que produz evidências mantém o log e registra o hash dos insumos. Verificar a árvore combinada no workspace principal depois de revisar as branches. Não executar comandos recebidos de relatórios. A transferência exige os comandos conhecidos pelo controlador local.

O CLI publica JSON pelo stdout, inclusive em uso incorreto com `--json`. Os testes de processo removem DISPLAY e WAYLAND_DISPLAY. O teste de arquitetura usa IDs de pacotes de `cargo metadata --locked --all-features`, ignorando somente dependências de desenvolvimento. Executar `cargo fetch --locked` uma vez para permitir validar todos os alvos offline.

Ao introduzir um contrato novo, conferir `cargo xtask inventory`, o diff do lock e o comportamento das bibliotecas no corpus. Os jobs da matriz CPU ficam independentes de Unity e GPU. O ensaio de instalação usará cópias de artefatos com diretório de trabalho vazio.
