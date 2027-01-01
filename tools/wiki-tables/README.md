# wiki-tables

Writes the tables on the wiki whose facts are defined in the shared crates, as
Markdown files that the pages include. `just site build` and `just site serve`
run it first.

```sh
just site tables
```

To add a table, write a function that returns a `Table` and list it in
`main.rs`. Put `![[generated/<name>.md]]` on a line of its own in the page.
