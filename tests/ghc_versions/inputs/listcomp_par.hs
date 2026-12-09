{-# LANGUAGE ParallelListComp #-}
module M where
f xs ys = [(x, y) | x <- xs | y <- ys, (True)]
