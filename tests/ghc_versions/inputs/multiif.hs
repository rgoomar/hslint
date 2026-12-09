{-# LANGUAGE MultiWayIf #-}
module M where
f x = if | x > 1 -> (1) | otherwise -> 2
