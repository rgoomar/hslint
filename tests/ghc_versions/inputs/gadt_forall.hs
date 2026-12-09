{-# LANGUAGE GADTs, RequiredTypeArguments, PolyKinds #-}
module M where
data KindVal a where
  K :: forall k. forall (a::k) -> k -> KindVal a
z = (1)
