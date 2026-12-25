; Text objects for Vim's af/if, ac/ic and a/ (E373).

(method
  body: (_) @function.inside) @function.around

(singleton_method
  body: (_) @function.inside) @function.around

(class
  body: (_) @class.inside) @class.around

(module
  body: (_) @class.inside) @class.around

(singleton_class
  body: (_) @class.inside) @class.around

(comment) @comment.around
