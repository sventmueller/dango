; tree-sitter-rust's own query takes numbers for constants and constants for constructors.

(line_comment
  (doc_comment)) @comment.doc

(block_comment
  (doc_comment)) @comment.doc

[
  (integer_literal)
  (float_literal)
] @number

((identifier) @constant
  (#match? @constant "^[A-Z][A-Z0-9_]+$"))
