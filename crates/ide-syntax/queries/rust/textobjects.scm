; Text objects for Vim's af/if, ac/ic and a/ (E373). A comment's inside is its text without the delimiters, which
; ide-syntax works out itself.

(function_item
  body: (block) @function.inside) @function.around

(closure_expression
  body: (_) @function.inside) @function.around

(struct_item
  body: (_) @class.inside) @class.around

(union_item
  body: (_) @class.inside) @class.around

(enum_item
  body: (_) @class.inside) @class.around

(trait_item
  body: (_) @class.inside) @class.around

(impl_item
  body: (_) @class.inside) @class.around

(line_comment) @comment.around

(block_comment) @comment.around
