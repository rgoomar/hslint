module M where
g :: Num a => a -> a
g = id
{-# SPECIALISE g :: Int -> Int, Float -> Float #-}
z = (1)
