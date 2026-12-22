; Text objects for Vim's af/if, ac/ic and a/ (E373).

(function_declaration
  body: (_) @function.inside) @function.around

(generator_function_declaration
  body: (_) @function.inside) @function.around

(function_expression
  body: (_) @function.inside) @function.around

(generator_function
  body: (_) @function.inside) @function.around

(arrow_function
  body: (_) @function.inside) @function.around

(method_definition
  body: (_) @function.inside) @function.around

(class_declaration
  body: (_) @class.inside) @class.around

(class
  body: (_) @class.inside) @class.around

(comment) @comment.around
