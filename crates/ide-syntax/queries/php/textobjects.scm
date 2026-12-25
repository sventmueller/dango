; Text objects for Vim's af/if, ac/ic and a/ (E373).

(function_definition
  body: (_) @function.inside) @function.around

(method_declaration
  body: (_) @function.inside) @function.around

(anonymous_function
  body: (_) @function.inside) @function.around

(arrow_function
  body: (_) @function.inside) @function.around

(class_declaration
  body: (_) @class.inside) @class.around

(interface_declaration
  body: (_) @class.inside) @class.around

(trait_declaration
  body: (_) @class.inside) @class.around

(enum_declaration
  body: (_) @class.inside) @class.around

(comment) @comment.around
