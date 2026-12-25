; Text objects for Vim's af/if, ac/ic and a/ (E373).

(method_declaration
  body: (_) @function.inside) @function.around

(constructor_declaration
  body: (_) @function.inside) @function.around

(compact_constructor_declaration
  body: (_) @function.inside) @function.around

(lambda_expression
  body: (_) @function.inside) @function.around

(class_declaration
  body: (_) @class.inside) @class.around

(interface_declaration
  body: (_) @class.inside) @class.around

(enum_declaration
  body: (_) @class.inside) @class.around

(record_declaration
  body: (_) @class.inside) @class.around

(annotation_type_declaration
  body: (_) @class.inside) @class.around

(block_comment) @comment.around

(line_comment) @comment.around
