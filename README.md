# minisql

Mini motor de consulta SQL escrito em Rust, sem dependências externas. Carrega arquivos CSV como tabelas e executa `SELECT` com filtros, ordenação e limite.

## Sintaxe

```sql
SELECT (* | coluna1, coluna2) FROM tabela
  [WHERE coluna op valor [AND coluna op valor ...]]
  [ORDER BY coluna [ASC|DESC]]
  [LIMIT n]
```

- Operadores: `=`, `!=`, `<`, `<=`, `>`, `>=`.
- Textos entre aspas simples (`'Maués'`). Aspa dentro do texto: `''`.
- Comparações são numéricas quando os dois lados são números.
- O nome da tabela é o nome do arquivo CSV (`dados/clientes.csv` → `clientes`).

## Como rodar

```sh
cargo run -- dados          # abre o prompt lendo consultas da entrada padrão
cargo test
```

Exemplo:

```
SELECT nome, saldo FROM clientes WHERE cidade = 'Maués' ORDER BY saldo DESC
```

## Limitações

Não há JOIN, GROUP BY, INSERT/UPDATE/DELETE, nem índices. Os dados ficam inteiros em memória.
