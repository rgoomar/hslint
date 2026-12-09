foo = [x + 1 | x <- [1..10], let y = even x, y]
