foo = [x + 1 | x <- [1..10], even x, dont_reorder_guards]
