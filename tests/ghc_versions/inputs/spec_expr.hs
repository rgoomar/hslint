module M where
f :: a -> Bool -> Char
f = undefined
{-# SPECIALISE f @Int False :: Int -> Char #-}
z = (1)
