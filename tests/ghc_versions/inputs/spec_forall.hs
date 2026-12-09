module M where
f :: a -> a
f = id
{-# SPECIALISE forall a. f (undefined :: [a]) #-}
z = (1)
