module M where
f :: a -> a
f = id
{-# SPECIALISE (f :: Int -> Int) #-}
z = (1)
