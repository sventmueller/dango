; Text objects for Vim's af/if, ac/ic and a/ (E373). A decorated definition and the definition inside it share their
; inside; ide-syntax keeps the larger, with the decorators.

(function_definition
  body: (_) @function.inside) @function.around

(decorated_definition
  definition: (function_definition
    body: (_) @function.inside)) @function.around

(lambda
  body: (_) @function.inside) @function.around

(class_definition
  body: (_) @class.inside) @class.around

(decorated_definition
  definition: (class_definition
    body: (_) @class.inside)) @class.around

(comment) @comment.around
