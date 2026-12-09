{-# LANGUAGE GADTs, RequiredTypeArguments, PolyKinds, RankNTypes #-}
module M where
data T a where
  K1 :: forall k. forall a. (Maybe a) -> T a
  K2 :: forall a. forall b -> (b) -> T a
  K3 :: forall a. Eq a => forall b. (b) -> (T a)
  K4 :: forall a. { f :: (Int) } -> T a
  K5 :: forall a -> forall b. (Maybe b) -> T a
data N where
  N :: forall a. (a) -> N
data P a = forall b. P (b) (Maybe a)
class C a where
  {-# MINIMAL f | (g, h) | (i | j) #-}
  f, g, h, i, j :: a
x = $( [d| class C a where
             {-# MINIMAL f | (g, h) | (i | j) #-}
             f :: a
           data T a where
             K :: forall k. forall a. (Maybe a) -> T a
             K2 :: forall a. Eq a => forall b. (b) -> (T a)
         |] ) y
