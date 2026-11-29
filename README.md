# minisql

Motor de consulta SQL escrito em Rust, sem dependências externas. Carrega arquivos CSV de uma pasta como tabelas e executa `SELECT` com filtros, agregações, agrupamento, ordenação e limite. Serve para perguntas rápidas sobre planilhas exportadas, sem subir um banco de dados.

## Uso

```sh
minisql dados                                              # abre o prompt
minisql dados -c "SELECT cidade, COUNT(*) FROM clientes GROUP BY cidade"
minisql dados -c "SELECT nome, saldo FROM clientes WHERE saldo > 100" --json
minisql dados -c "SELECT * FROM produtos" --csv > saida.csv
```

No prompt: `.tabelas`, `.colunas <tabela>`, `sair`.

Cada arquivo `nome.csv` vira a tabela `nome`. A primeira linha é o cabeçalho.

## Sintaxe

```sql
SELECT (* | coluna, ... | FUNÇÃO(coluna) | COUNT(*)) FROM tabela
  [WHERE coluna op valor [AND coluna op valor ...]]
  [GROUP BY coluna]
  [ORDER BY coluna | FUNÇÃO(coluna) [ASC|DESC]]
  [LIMIT n]
```

- **Operadores:** `=`, `!=` (ou `<>`), `<`, `<=`, `>`, `>=`.
- **Agregações:** `COUNT(*)`, `COUNT(coluna)` (ignora vazios), `SUM`, `AVG`, `MIN`, `MAX`. Sem `GROUP BY`, a consulta inteira vira um grupo.
- **Coluna simples junto de agregação** precisa estar no `GROUP BY`, como em SQL padrão.
- **Textos** entre aspas simples; aspa dentro do texto é `''`.
- **Comparações** são numéricas quando os dois lados são números, então `saldo < 150` funciona com `20` e `900`.
- **Números** em agregações saem com duas casas decimais quando não são inteiros.

## Exemplos

```sql
SELECT cidade, COUNT(*), AVG(saldo) FROM clientes GROUP BY cidade ORDER BY AVG(saldo) DESC
SELECT MAX(preco), MIN(preco) FROM produtos WHERE categoria = 'alimentos'
SELECT nome FROM clientes WHERE cidade = 'Maués' AND saldo >= 100 ORDER BY saldo DESC LIMIT 3
```

## Limitações

Não há `JOIN`, `HAVING`, `INSERT`, `UPDATE`, `DELETE` nem índices. Os dados ficam inteiros em memória, então é para arquivos de tamanho moderado.

## Desenvolvimento

```sh
cargo test
cargo clippy --all-targets -- -D warnings
```

## Licença

MIT. Veja [LICENSE](LICENSE).
