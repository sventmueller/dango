; Text objects for Vim's af/if, ac/ic and a/ (E373).

(function_declaration
  body: (block) @function.inside) @function.around

(method_declaration
  body: (block) @function.inside) @function.around

(func_literal
  body: (block) @function.inside) @function.around

; A single type declaration takes its keyword along; in a group `type ( ... )` each type stands alone.
((type_declaration
   (type_spec
     type: (struct_type (field_declaration_list) @class.inside))) @class.around
 (#not-match? @class.around "^type\\s*\\("))

((type_declaration
   (type_spec
     type: (interface_type) @class.inside)) @class.around
 (#not-match? @class.around "^type\\s*\\("))

(type_declaration
  "("
  (type_spec
    type: (struct_type (field_declaration_list) @class.inside)) @class.around)

(type_declaration
  "("
  (type_spec
    type: (interface_type) @class.inside) @class.around)

(comment) @comment.around
