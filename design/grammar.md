# Guppty Grammar

> [!NOTE]
> This grammar document is a non-normative quick reference. For the authoritative and versioned language definition, see the [Guppty Language Specification](specification.md).

This grammar matches the interpreter in `src/`. Keywords live in `src/syntax.rs` so you can change them in one place.

## Program

```
program        → statement* EOF
```

## Statements

```
statement      → expression_stmt
               | variable_decl
               | function_def
               | if_stmt
               | while_stmt
               | for_stmt
               | return_stmt

expression_stmt→ expression (";" | NEWLINE)?

variable_decl  → IDENTIFIER "=" expression (";" | NEWLINE)?

function_def   → IDENTIFIER "(" parameters? ")" NEWLINE INDENT statement* DEDENT

if_stmt        → "if" expression NEWLINE block
                 ("else" NEWLINE block)?

while_stmt     → "while" expression NEWLINE block

for_stmt       → "for" IDENTIFIER "in" expression NEWLINE INDENT statement* DEDENT

return_stmt    → "return" expression? (";" | NEWLINE)?

block          → INDENT statement* DEDENT
               | statement
```

## Expressions (precedence low → high)

```
expression     → or_expr
or_expr        → and_expr ("or" and_expr)*
and_expr       → equality ("and" equality)*
equality       → comparison (("==" | "!=") comparison)*
comparison     → additive (("<" | ">" | "<=" | ">=") additive)*
additive       → multiplicative (("+" | "-") multiplicative)*
multiplicative → unary (("*" | "/") unary)*
unary          → ("-" | "not") unary | postfix
postfix        → primary ("[" expression "]")*
primary        → literal
               | IDENTIFIER
               | IDENTIFIER "(" arguments? ")"
               | "range" "(" expression "through" expression ")"
               | "[" arguments? "]"
```

## Literals

```
literal        → STRING | CHAR | NUMBER | FLOAT | "true" | "false"
```

## Tokens

- **Keywords:** `for`, `in`, `range`, `through`, `if`, `else`, `while`, `return`, `and`, `or`, `not`, `true`, `false`
- **Operators:** `+`, `-`, `*`, `/`, `=`, `==`, `!=`, `<`, `>`, `<=`, `>=`
- **Structure:** indentation (`INDENT` / `DEDENT`), `//` line comments

## Built-in Functions

| Function | Description |
|----------|-------------|
| `out(...)` | Print values to stdout (space-separated) |
| `len(array)` | Return the number of items in an array |

Arrays may contain mixed or nested values. Indexes start at zero and must be whole numbers.
Negative or out-of-bounds indexes produce a located `IndexError`.

## Scoping

- Blocks (`if`, `while`, `for`, function bodies) create a new scope.
- Functions capture their defining environment (closures).
- `return` exits the current function with an optional value.

## Notes

- Indentation uses exactly four spaces per level. Tabs, mixed indentation, partial levels, and
  dedents that do not match an earlier block are errors.
- `//` starts a line or inline comment.
- Function definitions require an indented body after `name(...)`.
- Whole-number math stays exact across the full signed 64-bit range. Whole-number overflow is a
  runtime error. Math becomes floating point only when at least one input is a float.
