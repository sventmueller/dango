; Text objects for Vim's af/if, ac/ic and a/ (E373).

(method_declaration
  body: (_) @function.inside) @function.around

(constructor_declaration
  body: (_) @function.inside) @function.around

(destructor_declaration
  body: (_) @function.inside) @function.around

(local_function_statement
  body: (_) @function.inside) @function.around

(lambda_expression
  body: (_) @function.inside) @function.around

(class_declaration
  body: (_) @class.inside) @class.around

(struct_declaration
  body: (_) @class.inside) @class.around

(interface_declaration
  body: (_) @class.inside) @class.around

(enum_declaration
  body: (_) @class.inside) @class.around

(record_declaration
  body: (_) @class.inside) @class.around

(documentation_comment) @comment.around

(comment) @comment.around
