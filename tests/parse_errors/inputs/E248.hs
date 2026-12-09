{-# LANGUAGE CPP, TypeFamilies, MagicHash #-}
module M where
type family L a b where
  +L Int Int = Bool
