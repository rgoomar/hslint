module M where
quote x = x
splice = 1
f quote = quote
g :: quote -> quote
g = id
h = quote (splice)
