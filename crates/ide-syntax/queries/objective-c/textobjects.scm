; Text objects for Vim's af/if, ac/ic and a/ (E373).

(function_definition
  body: (_) @function.inside) @function.around

(struct_specifier
  body: (_) @class.inside) @class.around

(union_specifier
  body: (_) @class.inside) @class.around

(enum_specifier
  body: (_) @class.inside) @class.around

(method_definition
  (compound_statement) @function.inside) @function.around

(block_literal
  (compound_statement) @function.inside) @function.around

(class_interface) @class.around

(class_implementation) @class.around

(protocol_declaration) @class.around

(comment) @comment.around
