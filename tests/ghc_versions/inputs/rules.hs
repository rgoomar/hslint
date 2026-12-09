module M where
{-# RULES "r" forall a. f (g a) = h a #-}
{-# RULES "s" forall a. forall (x :: a). f x = x #-}
z = (1)
