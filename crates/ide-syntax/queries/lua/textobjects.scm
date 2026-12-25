; Text objects for Vim's af/if, ac/ic and a/ (E373).

(function_declaration
  body: (_) @function.inside) @function.around

(function_definition
  body: (_) @function.inside) @function.around

(comment) @comment.around
