{-# LANGUAGE GADTs, RequiredTypeArguments #-}
module M where
data T a where
  Typed :: forall a -> a -> T a
z = (1)
