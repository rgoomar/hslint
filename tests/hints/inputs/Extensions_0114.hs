{-# LANGUAGE TypeOperators, TypeFamilies #-} 
type family Foo a b :: Type where Foo a b = (<+>) a b
