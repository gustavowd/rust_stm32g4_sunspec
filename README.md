# Servidor Modbus RTU / SunSpec

O firmware usa LPUART1 em 115200 baud, 8N1, com PA2 como TX e PA3 como RX.
Conecte TX ao RX do cliente, RX ao TX e os terras em comum. Use sinais UART
compatíveis com 3,3 V; não conecte diretamente a uma interface RS-485 ou RS-232.
O endereço Modbus inicial é 1.

O mapa SunSpec da biblioteca local começa no endereço Modbus **40000 no PDU**
(sem conversão adicional de notação 4xxxx). A função 03 lê holding registers:

| Endereço PDU | Conteúdo |
| --- | --- |
| 40000 | Assinatura SunSpec: `0x5375`, `0x6e53` |
| 40002 | Modelo 1, Common |
| 40068 | Endereço do dispositivo (DA) |
| 40070 | Modelo 213, medidor trifásico |
| 40196 | Marcador final: `0xffff`, `0x0000` |

Alguns clientes pedem endereços de registradores com base 1 ou usam a notação
4xxxx; ajuste a entrada conforme o cliente para enviar o endereço PDU 40000.
Para verificar a comunicação, leia quatro holding registers a partir de 40000:
os valores esperados são `0x5375`, `0x6e53`, `1`, `66`.

Os campos de identificação do modelo 1 são exemplos, não dados reais. O ponto
`A` do modelo 213 (registradores PDU 40072 e 40073, `float32`) é simulado:
começa em 0 e aumenta em 1 a cada segundo. Os demais pontos usam os valores
padrão da biblioteca; ainda não há medições reais. Os modelos são compartilhados
entre a tarefa principal e a UART por um mutex do Embassy.
As funções 06 e 16 escrevem apenas pontos permitidos pela biblioteca SunSpec.
Uma escrita válida em DA altera imediatamente o endereço Modbus para um valor
entre 1 e 247; alterações não são persistidas e o reinício restaura o endereço 1.
Coils, discrete inputs e input registers não são expostos.


```sh
cargo build --target thumbv7em-none-eabihf
cargo test --lib --target x86_64-unknown-linux-gnu
```

O enquadramento RTU usa os tempos de silêncio recomendados para velocidades
acima de 19200 baud: um timer encerra o quadro após 1750 µs sem bytes, e um
intervalo entre bytes superior a 750 µs invalida o quadro. O relógio do Embassy
está configurado com resolução de 10 µs. Os intervalos são
medidos quando a tarefa lê os bytes, não diretamente na linha UART; a
temporização e a comunicação precisam ser verificadas na placa e com o cliente
Modbus utilizado.
