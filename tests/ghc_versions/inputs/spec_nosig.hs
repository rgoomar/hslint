module M where
f :: a -> a
f = id
{-# SPECIALISE f @Int #-}
z = (1)
