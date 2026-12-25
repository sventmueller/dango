; Text objects for Vim's af/if, ac/ic and a/ (E373).

(function_declaration
  body: (_) @function.inside) @function.around

(init_declaration
  body: (_) @function.inside) @function.around

(deinit_declaration
  body: (_) @function.inside) @function.around

(class_declaration
  body: (_) @class.inside) @class.around

(protocol_declaration
  body: (_) @class.inside) @class.around

(lambda_literal) @function.around

(multiline_comment) @comment.around

(comment) @comment.around
