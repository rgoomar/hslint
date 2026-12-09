{-# LANGUAGE TypeFamilies, TypeFamilyDependencies #-}
module M where
class C a where
  type F a :: Type | a -> b
